// Mission Skipper: a Kerosene addon (F3 > Addons > Mission Skipper) that marks a story mission as completed.
//
// Kerosene's own "Skip to Next Checkpoint" row does nothing: the game has no native for it. ViceHook can do it another
// way: its `flow pass` hands a mission on offer the result "completed", through the game's own result handler, as the
// mission's end does. This addon puts that in the menu and adds what keeps the save safe:
//   - a byte-checked copy of the saves before every skip; no copy, no skip;
//   - never during a mission, a loading screen, a fade, a character switch or while dead;
//   - the saves folder itself is only ever read: the game writes the new state with its normal autosave.
// storylist.h is from ViceHook (MIT, Ethan Aldrich); kerosene_addon.h is from Kerosene (MIT, ACDevkit). See NOTICE.md.
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <initializer_list>
#include <set>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <vector>

#include "kerosene_addon.h"
#include "storylist.h"

namespace fs = std::filesystem;

namespace {

constexpr uint32_t kBuild = 1794606036;  // Xbox Series 1.0.2.1, the only build ViceHook's flow knows
constexpr uint32_t kRunnerTicking = 0x20;  // runner object: 1 while the story flow runs, 0 during a mission (ViceHook flow.cpp)
constexpr int kMaxOffers = 60;

// ---- ViceHook ---------------------------------------------------------------
struct Hook {
    int (*flowRun)(const char*, char*, int) = nullptr;
    void (*wait)(DWORD) = nullptr;
    void (*nativeInit)(uint64_t) = nullptr;
    void (*nativePush)(uint64_t) = nullptr;
    uint64_t* (*nativeCall)() = nullptr;
    BOOL (*nativeExists)(uint64_t) = nullptr;
    uint32_t (*gameVersion)() = nullptr;
    HMODULE dll = nullptr;

    bool load() {
        dll = GetModuleHandleW(L"ViceHook.dll");
        if (!dll) return false;
        auto get = [&](auto& fn, const char* name) {
            fn = reinterpret_cast<std::remove_reference_t<decltype(fn)>>(GetProcAddress(dll, name));
            return fn != nullptr;
        };
        return get(flowRun, "flowRun") & get(wait, "scriptWait") & get(nativeInit, "nativeInit") &
               get(nativePush, "nativePush64") & get(nativeCall, "nativeCall") & get(nativeExists, "nativeExists") &
               get(gameVersion, "getGameVersion");
    }
} g_vh;

uint64_t native(uint64_t id, std::initializer_list<uint64_t> args = {}) {
    if (!g_vh.nativeExists(id)) return 0;
    g_vh.nativeInit(id);
    for (uint64_t a : args) g_vh.nativePush(a);
    uint64_t* r = g_vh.nativeCall();
    return r ? r[0] : 0;
}

// ---- State ------------------------------------------------------------------
struct Offer {
    const StoryMission* m;
    uint32_t code;       // the result to give: 0 = completed / first choice
    std::string label;
};

const KeroseneApiV1* g_api;
KeroMenu g_page, g_armPage;
std::vector<Offer> g_offers;
std::string g_status = "Press Find Missions", g_lastBackup = "none yet";
ULONGLONG g_busy;  // when the running job started, 0 when idle
struct Job { const StoryMission* m; uint32_t code; };
Job g_job;  // what the queued job works on; only startJob sets it, and a job takes its own copy
const void* g_armedRow;                                   // the row pressed once, waiting for its second press
ULONGLONG g_armedAt;

void say(const std::string& s) {
    g_status = s;
    g_api->notify(g_api->context, s.c_str());
    g_api->log(g_api->context, KEROSENE_LOG_INFO, s.c_str());
}
void logText(const std::string& s) { g_api->log(g_api->context, KEROSENE_LOG_INFO, s.substr(0, 400).c_str()); }

// ---- The story flow -----------------------------------------------------------
std::string flow(const std::string& line) {
    static char out[262144];
    out[0] = 0;
    g_vh.flowRun(line.c_str(), out, sizeof out);
    return out;
}
bool has(const std::string& s, const char* what) { return s.find(what) != std::string::npos; }

std::vector<std::string> linesOf(const std::string& s) {
    std::vector<std::string> v;
    for (size_t at = 0; at <= s.size();) {
        size_t nl = s.find('\n', at);
        if (nl == std::string::npos) nl = s.size();
        v.push_back(s.substr(at, nl - at));
        at = nl + 1;
    }
    return v;
}

// Node ids of `flow active` / `flow finished`: lines made only of 8-digit hex words. The lines above them hold
// addresses (0x...), which are not node ids.
std::set<uint32_t> nodesIn(const std::string& text) {
    std::set<uint32_t> ids;
    for (const std::string& l : linesOf(text)) {
        std::vector<uint32_t> row;
        bool ok = true;
        for (size_t i = 0; i < l.size() && ok;) {
            if (l[i] == ' ') { ++i; continue; }
            size_t e = std::min(l.find(' ', i), l.size());
            std::string w = l.substr(i, e - i);
            ok = w.size() == 8 && w.find_first_not_of("0123456789ABCDEFabcdef") == std::string::npos;
            if (ok) row.push_back(static_cast<uint32_t>(strtoul(w.c_str(), nullptr, 16)));
            i = e;
        }
        if (ok) ids.insert(row.begin(), row.end());
    }
    return ids;
}

// One byte of the game's memory, or -1. Through ReadProcessMemory, which fails on an unmapped or freed page where a
// plain read would crash the game; it needs no compiler-specific exception handling either.
int readByte(uint64_t p) {
    uint8_t b = 0;
    SIZE_T got = 0;
    if (p < 0x10000 || !ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void*>(p), &b, 1, &got) || got != 1) return -1;
    return b;
}

enum class Run { Free, Mission, Unknown };
// Whether the story flow runs (free roam) or is held (a mission is in progress), from a flow answer's "runner 0x..." line.
// Read in the same frame as the answer: the game may move the object later.
Run runState(const std::string& text) {
    for (const std::string& l : linesOf(text))
        if (l.rfind("runner 0x", 0) == 0) {
            int b = readByte(strtoull(l.c_str() + 9, nullptr, 16) + kRunnerTicking);
            return b == 1 ? Run::Free : b == 0 ? Run::Mission : Run::Unknown;
        }
    return Run::Unknown;
}

std::string hex8(uint32_t v) { char b[16]; snprintf(b, sizeof b, "0x%08X", v); return b; }

// The mission waits for its result and nothing gave it one yet. maxCode: the highest choice it takes.
bool waiting(uint32_t node, uint32_t* maxCode) {
    std::string g = flow("guid " + hex8(node));
    size_t c = g.find("(codes 0..");
    if (c == std::string::npos || !has(g, "  result 0  ") || !has(g, "  listening 1  ")) return false;
    if (maxCode) *maxCode = static_cast<uint32_t>(strtoul(g.c_str() + c + 10, nullptr, 10));
    return true;
}

// "" when the moment is right for a skip, else why not.
std::string notNow() {
    if (native(0x6F9A64F38E2B40A7ull) & 0xFF) return "The game is loading: try again in a moment";
    if (native(0x20D007B80AB8D37Full) & 0xFF) return "The screen is faded out: try again in a moment";
    if (native(0xAD6886E212DF34E0ull) & 0xFF) return "Wait until the character switch is over";
    g_vh.nativeInit(0x6471F11FF69D8A77ull);  // PLAYER_PED_ID: a 2-cell reference
    uint64_t* r = g_vh.nativeCall();
    uint64_t a = r ? r[0] : 0, b = r ? r[1] : 0;
    if (!a && !b) return "The player isn't in the world yet";
    if (native(0x18AFB44582A4E077ull, {a, b}) & 0xFF) return "Wait until you are back on your feet";
    std::string st = flow("");
    Run run = runState(st);
    if (run == Run::Mission) return "A mission is running. Quit it first (pause menu), then skip it here";
    if (run == Run::Unknown) return "The story didn't answer. Nothing was changed";
    return "";
}

// ---- Save copies --------------------------------------------------------------
std::wstring larpRoot() {  // the folder that holds data\ : above ViceHook.dll's mods folder
    wchar_t p[MAX_PATH];
    GetModuleFileNameW(g_vh.dll, p, MAX_PATH);
    std::error_code ec;
    for (fs::path d = fs::path(p).parent_path().parent_path(); !d.empty() && d != d.parent_path(); d = d.parent_path()) {
        if (fs::is_directory(d / "data", ec)) return d.wstring();
        if (d.filename() != L"bin") break;
    }
    return L"";
}

struct SaveFile { fs::path rel; uintmax_t size; fs::file_time_type time; bool operator==(const SaveFile& o) const { return rel == o.rel && size == o.size && time == o.time; } };
std::vector<SaveFile> listSaves(const fs::path& dir) {
    std::vector<SaveFile> v;
    for (auto& e : fs::recursive_directory_iterator(dir))
        if (e.is_regular_file()) v.push_back({fs::relative(e.path(), dir), e.file_size(), e.last_write_time()});
    std::sort(v.begin(), v.end(), [](const SaveFile& a, const SaveFile& b) { return a.rel < b.rel; });
    return v;
}
std::string bytesOf(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    if (!f) throw std::runtime_error("can't read " + p.filename().string());
    return std::string(std::istreambuf_iterator<char>(f), {});
}

// Copies every saves folder under data\ to data\<title>\mission-skip-backups\<time>\ and compares each file byte for
// byte. Starts over when the game wrote a save meanwhile. "" when done, else why not.
std::string backUp(const char* why) {
    const fs::path root = larpRoot();
    if (root.empty()) return "the game's data folder wasn't found";
    std::string last = "no saves were found";
    for (int attempt = 0; attempt < 5; ++attempt) {
        if (attempt) g_vh.wait(1500);
        fs::path tmp;  // the copy being made; only ever our own .partial folder
        try {
            int copied = 0;
            std::string shown;
            bool changed = false;
            for (auto& title : fs::directory_iterator(root / "data")) {
                const fs::path src = title.path() / "saves";
                if (!fs::is_directory(src)) continue;
                const auto before = listSaves(src);
                if (before.empty()) continue;
                SYSTEMTIME t;
                GetLocalTime(&t);
                char stamp[40];
                snprintf(stamp, sizeof stamp, "%04d%02d%02d-%02d%02d%02d-%03d", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
                const fs::path home = title.path() / "mission-skip-backups", dst = home / stamp;
                tmp = home / (std::string(stamp) + ".partial");
                for (auto& f : before) {
                    fs::create_directories((tmp / "saves" / f.rel).parent_path());
                    fs::copy_file(src / f.rel, tmp / "saves" / f.rel);
                    if (bytesOf(src / f.rel) != bytesOf(tmp / "saves" / f.rel)) throw std::runtime_error("the copy differs from the save");
                }
                if (listSaves(src) != before) {  // the game saved while we copied
                    fs::remove_all(tmp);
                    changed = true;
                    break;
                }
                std::ofstream(tmp / "why.txt") << why << "\n";
                fs::rename(tmp, dst);
                tmp.clear();
                copied += static_cast<int>(before.size());
                shown = stamp;
            }
            if (changed) { last = "the game was saving"; continue; }
            if (!copied) return last;
            g_lastBackup = shown;
            logText("saves copied and checked: " + std::to_string(copied) + " files, " + shown + " (" + why + ")");
            return "";
        } catch (const std::exception& e) {
            logText(std::string("backup: ") + e.what());
            last = "a save file couldn't be copied";
            std::error_code ec;
            if (!tmp.empty()) fs::remove_all(tmp, ec);
        }
    }
    return last;
}

// ---- The menu -----------------------------------------------------------------
std::string title(const StoryMission& m) { return std::string(m.title) + " (chapter " + std::to_string(m.chapter) + ")"; }

// The first press of a row asks, the second within 4 s does it.
bool confirmed(const void* row, const char* question) {
    if (g_armedRow == row && GetTickCount64() - g_armedAt < 4000) { g_armedRow = nullptr; return true; }
    g_armedRow = row;
    g_armedAt = GetTickCount64();
    g_api->notify(g_api->context, question);
    return false;
}

void startJob(const char* label, KeroJobFn fn, Job what = {}) {
    if (g_busy && GetTickCount64() - g_busy < 120000) return g_api->notify(g_api->context, "Still working on the last one");
    g_job = what;  // after the check: a press while a skip runs must not change what it skips
    g_busy = GetTickCount64();  // a job that crashed never clears it: it counts as over after two minutes
    if (g_api->post_job(g_api->context, label, fn, nullptr) != KEROSENE_OK) {
        g_busy = 0;
        g_api->notify(g_api->context, "Kerosene is busy: try again");
    }
}
// Clears g_busy however the job ends.
struct Busy { ~Busy() { g_busy = 0; } };

void buildPages();

std::string findOffers() {
    g_offers.clear();
    const std::string text = flow("active 100000");
    const std::set<uint32_t> active = nodesIn(text);
    const Run run = runState(text);
    if (active.empty()) return "The story didn't answer: load your game first, then try again";
    for (const StoryMission& m : kStory) {
        uint32_t maxCode = 0;
        if (!active.count(m.node) || g_offers.size() >= kMaxOffers) continue;
        g_vh.wait(0);  // each question searches the script memory: one per frame
        if (!waiting(m.node, &maxCode)) continue;
        for (uint32_t c = 0; c <= maxCode && g_offers.size() < kMaxOffers; ++c)
            g_offers.push_back({&m, c, "Skip: " + title(m) + (maxCode ? " - choice " + std::to_string(c + 1) : "")});
    }
    if (run == Run::Mission) return "A mission is running. Quit it first (pause menu), then skip it here";
    if (g_offers.empty()) return "No mission to skip right now: play on until one shows on the map";
    return std::to_string(g_offers.size()) + (g_offers.size() == 1 ? " mission" : " rows") + " to skip";
}

void findJob(void*) {
    Busy b;
    const std::string result = findOffers();
    buildPages();
    say(result);
}

uint32_t joaat(const char* s) {
    uint32_t h = 0;
    for (; *s; ++s) { h += static_cast<uint8_t>(tolower(static_cast<uint8_t>(*s))); h += h << 10; h ^= h >> 6; }
    h += h << 3; h ^= h >> 11; return h + (h << 15);
}

// ViceHook also sends the "passed" marks (statistics, discovery) of a mission, but only for the missions to chapter 2,
// whose name hash it knows. The hash is the joaat of the mission id (equal for all 14 that can be compared), so the
// same three calls are made here for the others with a known id.
void sendMarks(const StoryMission& m) {
    if (!*m.id) return;
    const uint32_t name = joaat(m.id);
    if (!g_vh.nativeExists(0xF7049FB4CE6EA969ull) || !g_vh.nativeExists(0xB3482A05B38622A2ull) || !g_vh.nativeExists(0xD247C0815238CA93ull)) return;
    native(0xF7049FB4CE6EA969ull, {name, 7});
    native(0xB3482A05B38622A2ull, {name});
    g_vh.wait(0);
    native(0xD247C0815238CA93ull, {name, 1, 0});
    logText(std::string("statistics marks sent for ") + m.id);
}

void skipJob(void*) {
    Busy b;
    const Job job = g_job;
    const StoryMission& m = *job.m;
    const std::string name = title(m);
    // Free roam has to hold for three seconds, so a mission that is just starting or cleaning up is left alone.
    for (int i = 0; i < 4; ++i) {
        if (i) g_vh.wait(1000);
        if (std::string e = notNow(); !e.empty()) return say(e);
    }
    g_status = "Backing up your saves first...";
    if (std::string e = backUp(("before skipping " + name).c_str()); !e.empty())
        return say("Not skipped: the backup failed (" + e + "). Nothing was changed");
    std::string out;
    for (int i = 0; i < 120; ++i) {
        if (std::string e = notNow(); !e.empty()) return say(e);
        uint32_t maxCode = 0;
        if (!waiting(m.node, &maxCode) || job.code > maxCode) return say(name + " isn't on offer any more. Nothing was changed");
        out = flow("pass " + hex8(m.node) + " " + std::to_string(job.code));
        if (!has(out, "try again")) break;  // only said when nothing was done: the story's script wasn't the current one
        g_vh.wait(0);
    }
    for (auto& l : linesOf(out)) logText(l);
    if (has(out, "how far it got is unknown"))
        return say("Something went wrong. Close the game WITHOUT saving and restore backup " + g_lastBackup);
    if (!has(out, "the handler returned")) return say("The game refused the skip. Nothing was changed (see ViceHook.log)");
    if (has(out, "the content name hash is unknown")) sendMarks(m);
    bool gone = false;
    for (int i = 0; i < 15 && !gone; ++i) {
        g_vh.wait(1000);
        const std::string text = flow("active 100000");
        const std::set<uint32_t> active = nodesIn(text);
        gone = !active.empty() && !active.count(m.node);
    }
    findOffers();
    buildPages();
    say(gone ? "Skipped: " + name + ". Let the game autosave before you quit"
             : name + ": done, but the story hasn't moved on yet. Wait, then Find Missions");
}

void armJob(void*) {
    Busy b;
    const StoryMission& m = *g_job.m;
    if (std::string e = backUp(("before setting the skip of " + title(m)).c_str()); !e.empty())
        return say("Not set: the backup failed (" + e + "). Nothing was changed");
    const std::string out = flow("arm " + hex8(m.node));
    for (auto& l : linesOf(out)) logText(l);
    say(has(out, "armed: ") ? title(m) + " will be skipped the moment it comes up. Set it again after loading a save"
                            : "The game refused. Nothing was changed (see ViceHook.log)");
}

void backupJob(void*) {
    Busy b;
    const std::string e = backUp("made by hand");
    say(e.empty() ? "Saves backed up: " + g_lastBackup : "Backup failed: " + e);
}

void clearArmed(void*) {
    const std::string out = flow("arm clear");
    say(has(out, "no node armed") ? "No automatic skips are set now" : "The game didn't answer");
}

void listArmJob(void*);
void armPageTop() {
    void* c = g_api->context;
    g_armedRow = nullptr;
    g_api->menu_clear(c, g_armPage);
    g_api->add_action(c, g_armPage, "Show The List", "Lists the missions still ahead of you that start by themselves.", [](void*) { startJob("Listing missions", listArmJob); }, nullptr);
    g_api->add_action(c, g_armPage, "Cancel Automatic Skips", "Forgets every mission set on this page.", clearArmed, nullptr);
}

void listArmJob(void*) {
    Busy b;
    const std::string text = flow("finished 100000");
    const std::set<uint32_t> finished = nodesIn(text);
    void* c = g_api->context;
    armPageTop();
    int n = 0;
    for (const StoryMission& m : kStory) {
        if (!m.selfStart || finished.count(m.node)) continue;
        ++n;
        g_api->add_action(c, g_armPage, title(m).c_str(),
                          "Skips this mission the moment the story reaches it, before it can start. Your saves are backed up now. Press twice.",
                          [](void* u) {
                              if (!confirmed(u, "Press again to skip this one when it comes up")) return;
                              startJob("Setting the skip", armJob, {static_cast<const StoryMission*>(u), 0});
                          }, const_cast<StoryMission*>(&m));
    }
    say(has(text, "finished nodes") ? std::to_string(n) + " missions ahead that start by themselves" : "The story didn't answer: the list shows all of them");
}

void showText(void* user, char* out, uint32_t cap) { snprintf(out, cap, "%s", static_cast<std::string*>(user)->c_str()); }

void buildPages() {
    void* c = g_api->context;
    g_armedRow = nullptr;  // the rows move: a first press on an old one doesn't count
    g_api->menu_clear(c, g_page);
    g_api->add_info(c, g_page, "Status", "What the skipper is doing.", showText, &g_status);
    g_api->add_action(c, g_page, "Find Missions", "Asks the game which missions are on offer now. Use it again after a mission or a loaded save.",
                      [](void*) { g_status = "Looking..."; startJob("Finding missions", findJob); }, nullptr);
    for (Offer& o : g_offers)
        g_api->add_action(c, g_page, o.label.c_str(),
                          "Marks this mission as completed, the way its own ending does, and moves the story on. Your saves are backed up first. "
                          "Money or items picked up inside the mission are not given. Press twice.",
                          [](void* u) {
                              const size_t i = reinterpret_cast<size_t>(u);
                              if (i >= g_offers.size() || !confirmed(&g_offers[i], "Press again to skip this mission")) return;
                              startJob("Skipping a mission", skipJob, {g_offers[i].m, g_offers[i].code});
                          }, reinterpret_cast<void*>(&o - g_offers.data()));
    g_api->add_link(c, g_page, "Missions That Start By Themselves", "Some missions start with no marker on the map. Set them here and they are skipped when they come up.", g_armPage);
    g_api->add_action(c, g_page, "Back Up Saves Now", "Copies your saves and checks the copy.", [](void*) { startJob("Backing up", backupJob); }, nullptr);
    g_api->add_info(c, g_page, "Last Backup", "In data\\<game>\\mission-skip-backups. To go back: close the game and run Restore-Mission-Skip-Backup.cmd.", showText, &g_lastBackup);
}

}  // namespace

extern "C" {
KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_info(KeroseneAddonInfoV1* out) {
    out->abi_major = KEROSENE_ADDON_ABI_MAJOR;
    out->abi_minor = 1;
    snprintf(out->id, sizeof out->id, "local.mission-skipper");
    snprintf(out->name, sizeof out->name, "Mission Skipper");
    snprintf(out->version, sizeof out->version, "1.0");
    return KEROSENE_OK;
}

KEROSENE_EXPORT int32_t KEROSENE_CALL kerosene_addon_init(const KeroseneApiV1* api) {
    if (!KEROSENE_API_HAS(api, menu_clear)) return KEROSENE_UNSUPPORTED_ABI;
    g_api = api;
    g_busy = 0;
    void* c = api->context;
    g_page = api->menu_create(c, "Mission Skipper");
    g_armPage = api->menu_create(c, "Missions That Start By Themselves");
    if (!g_vh.load() || g_vh.gameVersion() != kBuild) {
        api->add_info(c, g_page, "Needs ViceHook 0.6 and game 1.0.2.1", "This build of the game or of ViceHook isn't the one the skipper knows, so it does nothing.", nullptr, nullptr);
        return KEROSENE_OK;
    }
    armPageTop();
    buildPages();
    return KEROSENE_OK;
}

KEROSENE_EXPORT void KEROSENE_CALL kerosene_addon_shutdown(void) { g_offers.clear(); }
}
