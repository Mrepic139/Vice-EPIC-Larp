// GG Extras: the aim test range (1.4.0), on F9's Weapons page under the aim assist's sliders. Included by
// gg_extras.cpp, inside its namespace, after realism.inl.
//
// "Go to aim test range" takes you to an open, quiet spot (an airfield in the country unless "Set test range here" kept
// one of your own in gg-extras.ini) through GG Extras' own teleport, so it lands the way every GG Extras teleport lands
// and is refused while a teleport or a benchmark is under way. On the range:
//   - everyone around counts as a target for the aim assist, not only who is fighting you, so the peds you spawn there
//     with Kerosene's spawner are targets too;
//   - three targets stand still at 10, 25 and 50 m in front of you, if ViceHook can spawn peds (its spawnPed, looked up
//     by name, with your own model). Kerosene's changelog (0.3.0) reports ViceHook's spawning failing on this game
//     build; then you are told so and the range works without them;
//   - a line in the top right corner (where the benchmark counts down) says what the sliders are set to, whether the
//     assist is acting this moment, and how far away the point under the crosshair is. It also shows for a few seconds
//     after a slider moves anywhere, and F9's "Aim assist now" row says the same.
// "Leave test range" takes you back where you were. The targets are deleted then, and also when you go more than 250 m
// from the range, on Turn Everything Off, and when GG Extras is switched off. Nothing is written but the range's spot,
// and only by "Set test range here".
//
// Cost: off the range, a few loads a frame (has a slider moved, is a GG menu open); on it, the read-out four times a
// second (one line probe).
namespace range {
// An airfield in Kelly County (community map data, see NOTICE.md): flat, open, far from traffic. Its height is found
// on landing.
constexpr float kDefaultX = -4257.0f, kDefaultY = 5549.9f;
constexpr float kRadius = 250.f;                // metres from the range: further and you have left it
constexpr float kMarks[] = {10.f, 25.f, 50.f};  // the targets, ahead of you
constexpr int kTargets = 3;
constexpr float kTuneShow = 5.f;                // seconds of play the corner line shows after a slider moved
constexpr float kProbeEvery = 0.25f;            // seconds: the crosshair's distance is measured this often
constexpr float kFinder = 100.f;                // metres the crosshair's distance is measured to
const char* const kLabel = "the aim test range";

struct Range {
    bool on = false;
    Spot home;      // where you were before
    float x = 0.f, y = 0.f;
    Entity peds[kTargets];
    int made = 0;
};
Range g_rg;
Spot g_own;               // "Set test range here"
bool g_haveOwn = false;
bool g_canFind = false;   // the natives the crosshair's distance needs are there
bool g_canHold = false;   // and the ones the targets need
float g_lookIn = 0.f;     // seconds of play until the next look at whether you are still on the range

// What the read-out says is rebuilt only when it changes (a slider, the assist acting or not, the range), and the
// crosshair's distance four times a second. Its clocks count the game's time (Kerosene's tick), not the PC's.
struct Readout {
    int32_t ctl = -1;               // F9's "Aim assist now"
    const char* why = nullptr;      // why the aim assist can't work here: that row says it and nothing else
    float seen[4] = {0.f, 0.f, 0.f, 0.f};
    bool primed = false;
    float tuneLeft = 0.f;           // seconds the corner line still shows after a slider moved
    int state = -1;                 // switched off, idle, engaged, as last shown
    bool onRange = false;
    float probeIn = 0.f;            // seconds until the crosshair's distance is measured again
    float dist = -2.f;              // the crosshair's distance as last measured
    bool cornerOn = false;          // our line is in the corner now
    char corner[96] = "";
    char label[200] = "";
} g_read;

bool here() { return g_rg.on; }

// ---- the targets ----------------------------------------------------------------------------------------------------
using SpawnPedFn = BOOL (*)(uint64_t, Vec3, float, Entity*);
// ViceHook's spawnPed, looked up rather than imported: a ViceHook without it leaves GG Extras loading.
SpawnPedFn spawnPedFn() {
    const HMODULE m = GetModuleHandleW(L"ViceHook.dll");
    const FARPROC proc = m ? GetProcAddress(m, "spawnPed") : nullptr;
    SpawnPedFn f = nullptr;
    if (proc) std::memcpy(&f, &proc, sizeof f);
    return f;
}

// Deletes the targets that are still there, as Kerosene deletes its own spawns. Script tick or Kerosene's UI fiber.
void clearTargets() {
    for (int i = 0; i < g_rg.made; ++i) {
        const Entity t = g_rg.peds[i];
        g_rg.peds[i] = Entity{};
        if (!exists(t) || t == me()) continue;
        n::SET_ENTITY_AS_MISSION_ENTITY(t);
        n::DELETE_PED(t);
        if (n::DOES_ENTITY_EXIST(t)) n::DELETE_ENTITY(t);
    }
    g_rg.made = 0;
}

// Worker fiber: up to three targets ahead of `e`, facing it, held still and unhurt. False when none could be made.
bool placeTargets(const Entity& e) {
    const SpawnPedFn spawn = spawnPedFn();
    const Entity p = me();
    if (!spawn || !g_canHold || !usable(p)) return false;
    const uint64_t model = n::GET_ENTITY_MODEL(p);  // your own: loaded, and a model the game takes for a ped
    if (!model) return false;
    n::REQUEST_MODEL(model);
    for (int waited = 0; !n::HAS_MODEL_LOADED(model); waited += 50) {
        if (waited >= 3000 || !usable(p)) {
            n::SET_MODEL_AS_NO_LONGER_NEEDED(model);
            return false;
        }
        scriptWait(50);
        n::REQUEST_MODEL(model);
    }
    const float facing = n::GET_ENTITY_HEADING(e) + 180.f;
    for (int i = 0; i < kTargets; ++i) {
        Vec3 at = n::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(e, vec(0.f, kMarks[i], 0.f));
        float gz;
        if (groundZ(at, &gz) && std::fabs(gz - at.z) < 15.f) at.z = gz + 0.5f;
        Entity t;
        if (!spawn(model, at, facing, &t) || !usable(t)) break;  // one refused: the others would be too
        g_rg.peds[g_rg.made++] = t;
        n::SET_ENTITY_VISIBLE(t, true);  // the game's own create leaves a new ped hidden (Kerosene shows each)
        n::SET_ENTITY_AS_MISSION_ENTITY(t);
        n::FREEZE_ENTITY_POSITION(t, true);
        n::SET_ENTITY_INVINCIBLE(t, true);
        n::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(t, true);
    }
    n::SET_MODEL_AS_NO_LONGER_NEEDED(model);
    return g_rg.made > 0;
}

// ---- going and leaving ----------------------------------------------------------------------------------------------
// Worker fiber, once the range teleport has landed `e` there.
void landed(const Entity& e, const Spot& home) {
    clearTargets();
    const Vec3 at = n::GET_ENTITY_COORDS(e);
    g_rg.on = true;
    g_rg.home = home;
    g_rg.x = at.x;
    g_rg.y = at.y;
    g_lookIn = 0.5f;
    g_read.probeIn = 0.f;  // the crosshair's distance at once
    g_read.dist = -2.f;
    logf(KEROSENE_LOG_INFO, "aim test range at (%.1f, %.1f), back to (%.1f, %.1f) on leaving", at.x, at.y, home.x, home.y);
    if (placeTargets(e)) {
        notify("GG Extras: targets ahead at 10, 25 and 50 m (%d of 3). Anyone here counts as a target", g_rg.made);
    } else {
        notify("GG Extras: no targets (ViceHook couldn't spawn them in this game build). Spawn some with Kerosene: "
               "anyone here counts as a target");
    }
}

void enter() {
    if (g_rg.on) return notify("GG Extras: you're on the aim test range (Leave test range takes you back)");
    if (g_ph.on) return notify("GG Extras: leave photo mode first");
    if (!usable(mover())) return notify("GG Extras: can't teleport right now");
    Request r = request(Mode::Ground, g_haveOwn ? g_own.x : kDefaultX, g_haveOwn ? g_own.y : kDefaultY,
                        g_haveOwn ? g_own.z : 0.f, kLabel);
    if (g_haveOwn) {
        r.hasHeading = true;
        r.heading = g_own.heading;
    }
    r.purpose = kToRange;
    go(r);  // refused while a teleport or a benchmark is under way, and says so
}

bool cornerFree() { return ggHas3() && !g_benchOn && !g_ph.on; }
// Our line out of the corner (unless the benchmark has it now).
void cornerOff() {
    if (g_read.cornerOn && !g_benchOn && ggHas3()) g_gg->bench_say(nullptr);
    g_read.cornerOn = false;
    g_read.corner[0] = 0;
}

// Off the range: the targets deleted and the corner line taken away (no tick may come after this: GG Extras switched
// off). `why` is said, if any.
void end(const char* why) {
    const bool was = g_rg.on;
    clearTargets();
    g_rg.on = false;
    g_read.tuneLeft = 0.f;
    cornerOff();
    if (was && why) notify("%s", why);
}

void leave() {
    if (!g_rg.on) return notify("GG Extras: you're not on the aim test range");
    const Spot home = g_rg.home;
    Request r = request(Mode::Exact, home.x, home.y, home.z, "where you were");
    r.hasHeading = true;
    r.heading = home.heading;
    r.remember = false;
    if (!go(r)) return;  // refused (still teleporting, a benchmark): you stay, and so do the targets
    // The range teleport put this spot on Go Back; you are going back to it now.
    if (!g_back.empty() && sameSpot(g_back.back().x, g_back.back().y, home.x, home.y)) g_back.pop_back();
    end(nullptr);
}

void setHere() {
    const Entity e = mover();
    if (!usable(e)) return notify("GG Extras: can't set the range here right now");
    const Spot s = spotOf(e);
    if (!finite3(s.x, s.y, s.z) || !std::isfinite(s.heading)) return notify("GG Extras: can't set the range here");
    g_own = s;
    g_haveOwn = true;
    Ini ini = readIni(ourIni());
    char buf[96];
    snprintf(buf, sizeof buf, "%.2f %.2f %.2f %.1f", s.x, s.y, s.z, s.heading);
    ini.set("aim_range", buf);
    notify(writeIni(ourIni(), ini, kIniHeader) ? "GG Extras: the aim test range is here now"
                                               : "GG Extras: the range is here for now (the file couldn't be written)");
}

// ---- the read-out ---------------------------------------------------------------------------------------------------
// How far away the point under the crosshair is: metres, -1 beyond kFinder, -2 unknown.
float crosshairDistance() {
    if (!g_canFind) return -2.f;
    const Vec3 cam = n::GET_GAMEPLAY_CAM_COORD(), rot = n::GET_GAMEPLAY_CAM_ROT();
    const float k = rotIsDegrees() ? feel::kRad : 1.f;
    const feel::V3 d = feel::dirOf(feel::Angles{rot.z * k, rot.x * k});
    if (!finite3(cam.x, cam.y, cam.z) || !feel::ok(d)) return -2.f;
    const Vec3 to = vec(cam.x + d.x * kFinder, cam.y + d.y * kFinder, cam.z + d.z * kFinder);
    const Entity p = me(), car = vehicleOf(p);
    bool hit = false;
    Vec3 stop;
    Entity met;
    if (!n::LOS_PROBE(cam, to, car.valid() ? car : p, &hit, &stop, &met)) return -2.f;
    if (!hit) return -1.f;
    const float m = dist3(cam, stop);
    return std::isfinite(m) ? m : -2.f;
}

// 0 switched off, 1 idle, 2 the assist acting.
int assistState() {
    if (!feelCan(kAimSlow) && !feelCan(kAimPull)) return 0;
    return g_feel.engaged > 0.f ? 2 : 1;
}

void say(char* out, size_t cap, bool corner) {
    const feel::AimTune t = aimTuneNow();
    const char* const kStates[] = {"( ) off", "( ) idle", "(*) engaged"};  // the corner keeps 80 characters
    const char* state = kStates[g_read.state >= 0 && g_read.state <= 2 ? g_read.state : 0];
    const float cone = t.cone / feel::kRad;
    if (!corner) {
        snprintf(out, cap, "Slow %.2f (look to %.0f %% on target), pull %.2f (up to %.0f deg/s), cone %g deg, range %.0f m. %s",
                 t.slow, feel::aimTuneSlowest(t) * 100.f, t.pull, feel::aimTunePullSpeed(t) / feel::kRad, cone, t.reach,
                 state);
        return;
    }
    char dist[32] = "";
    if (g_rg.on) {
        const float m = g_read.dist;
        if (m >= 0.f) snprintf(dist, sizeof dist, " | crosshair %.0f m", m);
        else if (m == -1.f) snprintf(dist, sizeof dist, " | crosshair >%.0f m", kFinder);
    }
    snprintf(out, cap, "Aim: slow %.2f pull %.2f cone %g range %.0f m | %s%s", t.slow, t.pull, cone, t.reach, state, dist);
}

// `dt`: the frame's length (Kerosene's tick says it).
void readTick(float dt) {
    if (!g_gg || g_mod < 0) return;
    g_feel.engaged = g_feel.engaged > dt ? g_feel.engaged - dt : 0.f;
    g_read.tuneLeft = g_read.tuneLeft > dt ? g_read.tuneLeft - dt : 0.f;
    bool changed = false;
    const int keys[4] = {sAimSlow, sAimPull, sAimCone, sAimRange};
    for (int i = 0; i < 4; ++i) {
        const float v = g_slide[keys[i]].load();
        if (v != g_read.seen[i]) {
            g_read.seen[i] = v;
            changed = true;
        }
    }
    if (changed && g_read.primed) g_read.tuneLeft = kTuneShow;  // tuning: shown wherever you are
    g_read.primed = true;
    const bool corner = g_rg.on || g_read.tuneLeft > 0.f;
    if (!corner && g_gg->menu_open() == 0) {
        if (g_read.cornerOn) cornerOff();
        return;
    }
    const int state = assistState();
    if (state != g_read.state || g_rg.on != g_read.onRange) changed = true;
    g_read.state = state;
    g_read.onRange = g_rg.on;
    if (g_rg.on && (g_read.probeIn -= dt) <= 0.f) {
        g_read.probeIn = kProbeEvery;
        const float m = crosshairDistance();
        if (m != g_read.dist) changed = true;
        g_read.dist = m;
    }
    char text[200];
    if (!g_read.why && (changed || g_read.label[0] == 0)) {
        say(text, sizeof text, false);
        if (g_read.ctl >= 0 && std::strcmp(text, g_read.label) != 0) {
            snprintf(g_read.label, sizeof g_read.label, "%s", text);
            g_gg->set_label(g_read.ctl, g_read.label);
        }
    }
    if (g_benchOn) {  // the benchmark's corner now: it takes its line away when it is done
        g_read.cornerOn = false;
        g_read.corner[0] = 0;
        return;
    }
    if (!corner || !cornerFree()) {
        if (g_read.cornerOn) cornerOff();
        return;
    }
    if (!changed && g_read.cornerOn) return;
    say(text, sizeof text, true);
    if (!g_read.cornerOn || std::strcmp(text, g_read.corner) != 0) {
        snprintf(g_read.corner, sizeof g_read.corner, "%s", text);
        g_gg->bench_say(g_read.corner);
        g_read.cornerOn = true;
    }
}

// ---- Kerosene's script tick -----------------------------------------------------------------------------------------
void tick() {
    const float dt = g_tickDt > 0.0 && std::isfinite(g_tickDt) ? feel::frame(float(g_tickDt)) : 1.f / 60.f;
    if (g_rg.on && (g_lookIn -= dt) <= 0.f) {
        g_lookIn = 0.5f;
        const Entity e = mover();
        if (exists(e) && !g_busy) {  // loading or a teleport: look again later
            const Vec3 at = n::GET_ENTITY_COORDS(e);
            const float dx = at.x - g_rg.x, dy = at.y - g_rg.y;
            if (finite3(at.x, at.y, at.z) && dx * dx + dy * dy > kRadius * kRadius)
                end("GG Extras: you left the aim test range, and its targets are gone");
        }
    }
    readTick(dt);
}

// GG Extras starting: the range's own spot, what the game offers, nothing on.
void init() {
    namespace id = gg::n::id;
    g_rg = Range{};
    g_read = Readout{};
    g_lookIn = 0.f;
    const Ini ini = readIni(ourIni());
    Spot s;
    g_haveOwn = sscanf(ini.get("aim_range").c_str(), "%f %f %f %f", &s.x, &s.y, &s.z, &s.heading) == 4 &&
                finite3(s.x, s.y, s.z) && std::isfinite(s.heading);
    if (g_haveOwn) g_own = s;
    g_canFind = haveNatives({id::GET_GAMEPLAY_CAM_COORD, id::GET_GAMEPLAY_CAM_ROT, id::LOS_PROBE, id::GET_SHAPE_TEST_RESULT});
    g_canHold = haveNatives({id::SET_ENTITY_AS_MISSION_ENTITY, id::DELETE_PED, id::FREEZE_ENTITY_POSITION,
                             id::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS});
}

// F9, on the Weapons page under the aim assist's sliders. `why`: the aim assist can't work here (the rows that need it
// say so; the teleports work all the same).
void rows(const char* why) {
    g_read.label[0] = 0;
    g_read.why = why;
    g_read.ctl = g_gg->add_label(g_mod, "Aim assist now", why ? why : "");
    g_gg->add_button(g_mod, "Go to aim test range",
                     "EXP: an open, quiet spot to tune the aim assist on. Anyone there counts as a target; a corner line "
                     "shows the values and when the assist acts.",
                     onGgButton, tag(cRangeGo));
    g_gg->add_button(g_mod, "Leave test range", "Back where you were before the range. Its targets are deleted.", onGgButton,
                     tag(cRangeLeave));
    g_gg->add_button(g_mod, "Set test range here", "Where you are now becomes the range. Kept in GG Extras' file.", onGgButton,
                     tag(cRangeSet));
}
}  // namespace range
