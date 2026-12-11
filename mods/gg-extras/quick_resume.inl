// GG Extras: Quick Resume Lite (included by gg_extras.cpp, inside its namespace).
//
// While the launcher's "Offer to resume where I left off" is on, GG Extras keeps where you are about every ten seconds
// (spot, heading, the vehicle's model, the time and the weather) in resume.txt, never with a wanted level. At the next
// start it reads last session's spot before writing anything, waits until you have been in free roam for five seconds
// (the screen faded in, no loading screen, no character switch, no wanted level), and asks: F9 > Teleport, "Yes,
// resume" or "No, start here" (or F3 > Addons > GG Extras > Teleport+). It never moves you on its own, and the offer
// ends after five minutes. The game gives a plugin no way to tell a mission from free roam: answer No during one.
//
// Yes lands you there the way every GG Extras teleport lands, sets the time and the weather (the weather the cycle's
// way, so it carries on changing; only one of the weathers GG Extras knows, kWeathers: any other hash in the file
// leaves the weather as it is), and, on foot, asks ViceHook for a vehicle of the same model. Paint is not kept: the
// game has no colour getter a plugin can use. No save file is read or written.
namespace resume {
enum State { kUnread, kNothing, kWaiting, kOffered, kDone };
State g_state = kUnread;
ResumeSpot g_kept;       // last session's spot (kWaiting, kOffered)
ResumeSpot g_taken;      // the one a resume job is taking you to
double g_calmSince = -1.0;
double g_lastLook = -1.0;
double g_offeredAt = 0.0;
double g_lastSave = -100.0;
int32_t g_label = -1;    // the F9 read-out
char g_shown[200] = "";
char g_summary[160] = "";

void setLabel(const char* text) {
    if (!g_gg || g_label < 0 || strcmp(text, g_shown) == 0) return;
    snprintf(g_shown, sizeof g_shown, "%s", text);
    g_gg->set_label(g_label, g_shown);
}

bool freeRoam(const Entity& p) {
    return usable(p) && n::IS_SCREEN_FADED_IN() && !n::GET_IS_LOADING_SCREEN_ACTIVE() && !n::IS_PLAYER_SWITCH_IN_PROGRESS() &&
           n::GET_PLAYER_WANTED_LEVEL(p) == 0;
}

void ago(char* out, size_t cap, uint64_t saved) {
    const uint64_t t = unixNow();
    if (!saved || saved > t + 60) {
        out[0] = 0;
        return;
    }
    const uint64_t s = t - saved;
    if (s < 120) snprintf(out, cap, ", saved just now");
    else if (s < 3600) snprintf(out, cap, ", saved %u min ago", unsigned(s / 60));
    else if (s < 2 * 86400) snprintf(out, cap, ", saved %u h ago", unsigned(s / 3600));
    else snprintf(out, cap, ", saved %u days ago", unsigned(s / 86400));
}

void save(const Entity& p) {
    const Entity car = vehicleOf(p);
    const bool inCar = car.valid() && exists(car);
    const Entity e = inCar ? car : p;
    const Vec3 at = n::GET_ENTITY_COORDS(e);
    const float h = n::GET_ENTITY_HEADING(e);
    if (!inWorld(at.x, at.y) || !std::isfinite(at.z) || at.z <= -2000.f || at.z >= 10000.f || !std::isfinite(h)) return;
    const uint64_t model = inCar ? n::GET_ENTITY_MODEL(car) : 0;
    Text t;
    t.put("larp-quick-resume 1\nsaved ");
    t.uint(unixNow());
    t.put("\nspot ");
    t.num(at.x, 2);
    t.ch(' ');
    t.num(at.y, 2);
    t.ch(' ');
    t.num(at.z, 2);
    t.ch(' ');
    t.num(std::remainder(double(h), 2.0 * 3.14159265358979), 4);
    t.ch('\n');
    if (model) {
        t.put("vehicle ");
        t.hex(model, 16);
        t.ch('\n');
    }
    const int hh = n::GET_CLOCK_HOURS(), mm = n::GET_CLOCK_MINUTES();
    if (hh >= 0 && hh < 24 && mm >= 0 && mm < 60) {
        t.put("clock ");
        t.uint(uint64_t(hh));
        t.ch(' ');
        t.uint(uint64_t(mm));
        t.ch('\n');
    }
    if (const uint32_t w = n::GET_NEXT_WEATHER_TYPE_HASH_NAME()) {
        t.put("weather ");
        t.hex(w, 8);
        t.ch('\n');
    }
    t.put("end\n");
    shared::sendResume(t);
}

void offer(const Entity& p) {
    const Vec3 here = n::GET_ENTITY_COORDS(mover());
    const double dx = g_kept.x - here.x, dy = g_kept.y - here.y, d = std::sqrt(dx * dx + dy * dy);
    if (!std::isfinite(d) || d < 50.0) {
        g_state = kDone;
        setLabel("You're where you left off.");
        return;
    }
    (void)p;
    char dist[48], when[48], clock[16] = "";
    if (d >= 1000.0) snprintf(dist, sizeof dist, "%.1f km %s of here", d / 1000.0, phone::compass(dx, dy));
    else snprintf(dist, sizeof dist, "%d m %s of here", int(d), phone::compass(dx, dy));
    ago(when, sizeof when, g_kept.saved);
    if (g_kept.hour >= 0) snprintf(clock, sizeof clock, ", %02d:%02d", g_kept.hour, g_kept.minute);
    snprintf(g_summary, sizeof g_summary, "%s%s%s%s", dist, g_kept.model ? ", in a vehicle" : "", clock, when);
    char text[200];
    snprintf(text, sizeof text, "%s. Yes or No below.", g_summary);
    setLabel(text);
    g_state = kOffered;
    g_offeredAt = now();
    char say[220];
    snprintf(say, sizeof say, "Resume where you left off? %s. F9 > Teleport: Yes or No", g_summary);
    if (g_gg) g_gg->notify(say);
    else if (g_api) g_api->notify(g_api->context, "Resume where you left off? F3 > Addons > GG Extras > Teleport+");
}

// ---- Yes ------------------------------------------------------------------------------------------------------------
using SpawnVehicleFn = BOOL (*)(uint64_t, Vec3, float, Entity*);
// ViceHook's spawnVehicle, looked up rather than imported: a ViceHook without it leaves GG Extras loading.
SpawnVehicleFn spawnVehicleFn() {
    static const SpawnVehicleFn fn = [] {
        const HMODULE m = GetModuleHandleW(L"ViceHook.dll");
        const FARPROC proc = m ? GetProcAddress(m, "spawnVehicle") : nullptr;
        SpawnVehicleFn f = nullptr;
        if (proc) std::memcpy(&f, &proc, sizeof f);
        return f;
    }();
    return fn;
}

// Worker fiber: a vehicle of `model` beside the player, and the player in its driver's seat.
bool bringVehicle(const Entity& p, uint64_t model, float heading) {
    const SpawnVehicleFn spawn = spawnVehicleFn();
    if (!spawn || !model || !n::IS_MODEL_A_VEHICLE(model)) return false;
    n::REQUEST_MODEL(model);
    for (int waited = 0; !n::HAS_MODEL_LOADED(model); waited += 50) {
        if (waited >= 5000 || !usable(p)) {
            n::SET_MODEL_AS_NO_LONGER_NEEDED(model);
            return false;
        }
        scriptWait(50);
        n::REQUEST_MODEL(model);
    }
    Vec3 at = n::GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS(p, vec(-3.f, 0.f, 0.f));
    float gz;
    if (groundZ(at, &gz) && std::fabs(gz - at.z) < 10.f) at.z = gz + 0.5f;
    Entity v;
    const BOOL ok = spawn(model, at, heading, &v);
    n::SET_MODEL_AS_NO_LONGER_NEEDED(model);
    if (!ok || !usable(v)) return false;
    n::SET_PED_INTO_VEHICLE(p, v, -1);
    return true;
}

// Worker fiber.
void KEROSENE_CALL job(void*) {
    struct Done {
        ~Done() { g_busy = false; }
    } done;
    const ResumeSpot r = g_taken;
    const Entity p = me();
    if (!usable(p)) {
        notify("GG Extras: can't resume right now");
        return;
    }
    const Entity e = mover();
    const Spot home = spotOf(e);
    g_watch.on = false;
    const Landing L = findGround(e, float(r.x), float(r.y), float(r.z));
    if (!usable(e)) return;
    if (!L.ok) {
        goHome(e, home);
        notify("GG Extras: where you left off didn't load, so you're back where you were");
        return;
    }
    const float up = L.water && isPed(e) ? 0.5f : lift(e);
    const float heading = float(r.heading);
    const Vec3 at = vec(float(r.x), float(r.y), L.z + up);
    place(e, at);
    n::SET_ENTITY_HEADING(e, heading);
    release(e);
    pushBack(home);
    if (r.hour >= 0) n::SET_CLOCK_TIME(r.hour, r.minute, 0);
    if (r.weather) n::SET_WEATHER_TYPE_IN_CYCLE(r.weather);
    const char* car = "";
    if (r.model && e == p && !L.water) {
        car = bringVehicle(p, r.model, heading) ? ", in a vehicle like yours" : " (your vehicle couldn't be brought back)";
    }
    const Entity now_ = mover();
    startWatch(now_, n::GET_ENTITY_COORDS(now_), L.water ? std::min(L.ground, L.z) - 10.f : L.ground - 4.f, home,
               "where you left off");
    logf(KEROSENE_LOG_INFO, "resume: (%.1f, %.1f) ground %.1f%s, vehicle %s", r.x, r.y, L.ground, L.water ? " (water)" : "",
         r.model ? (car[0] == ',' ? "brought" : "not brought") : "none");
    notify("GG Extras: back where you left off%s", car);
}

void answer(bool yes) {
    if (g_state != kOffered) {
        if (!shared::g_resumeOn.load()) return notify("GG Extras: turn on \"Offer to resume where I left off\" in the LarpCity launcher");
        return notify("GG Extras: nothing to resume right now");
    }
    if (!yes) {
        g_state = kDone;
        setLabel("Not resumed: you start here. Your spot is kept again as you play.");
        return notify("GG Extras: you start here");
    }
    const Entity p = me();
    if (!freeRoam(p)) return notify("GG Extras: not now (loading, a switch or a wanted level): try again in a moment");
    if (g_busy) return notify("GG Extras: still teleporting");
    g_taken = g_kept;
    g_busy = true;
    if (g_api->post_job(g_api->context, "GG Extras resume", job, nullptr) != KEROSENE_OK) {
        g_busy = false;
        return notify("GG Extras: Kerosene is busy, try again in a moment");
    }
    g_state = kDone;
    setLabel("Resumed. Your spot is kept again as you play.");
}

// Script tick.
void tick() {
    if (!shared::g_resumeOn.load()) {
        if (g_state == kWaiting || g_state == kOffered) g_state = kDone;  // switched off in the launcher: no offer
        setLabel("Off: turn on \"Offer to resume where I left off\" in the LarpCity launcher (Play page).");
        return;
    }
    if (g_state == kUnread) {
        ResumeSpot r;
        const int got = shared::resumeRead(&r);
        if (got == 0) return;
        if (got == 2) {
            g_kept = r;
            g_state = kWaiting;
            setLabel("Last session's spot is ready: it's offered once you are in free roam.");
        } else {
            g_state = kNothing;
        }
    }
    if (now() - g_lastLook < 0.5) return;
    g_lastLook = now();
    const Entity p = me();
    const bool calm = !g_busy && freeRoam(p);
    if (!calm) g_calmSince = -1.0;
    else if (g_calmSince < 0) g_calmSince = now();
    switch (g_state) {
    case kWaiting:
        if (g_calmSince >= 0 && now() - g_calmSince >= 5.0) offer(p);
        break;
    case kOffered:
        if (now() - g_offeredAt > 300.0) {
            g_state = kDone;
            setLabel("The offer ended (it lasts five minutes). Your spot is kept again as you play.");
        }
        break;
    case kNothing:
    case kDone:
        if (g_state == kNothing) setLabel("Nothing kept yet: your spot is kept as you play, for the next start.");
        if (calm && now() - g_lastSave >= 10.0) {
            g_lastSave = now();
            save(p);
        }
        break;
    default:
        break;
    }
}

// F9: the read-out and the two buttons, first on the Teleport page.
void rows() {
    g_shown[0] = 0;
    g_label = g_gg->add_label(g_mod, "Resume where you left off", "");
    g_gg->add_button(g_mod, "Yes, resume", "Back where you left off: spot, vehicle model, time and weather.", onGgButton,
                     tag(cResumeYes));
    g_gg->add_button(g_mod, "No, start here", "Stay where the game put you.", onGgButton, tag(cResumeNo));
}

void KEROSENE_CALL onResume(void*) { answer(true); }
void KEROSENE_CALL infoResume(void*, char* out, uint32_t cap) {
    if (!shared::g_resumeOn.load()) snprintf(out, cap, "off (launcher)");
    else if (g_state == kOffered) snprintf(out, cap, "%s", g_summary);
    else if (g_state == kWaiting) snprintf(out, cap, "waiting for free roam");
    else snprintf(out, cap, "nothing to resume");
}
}  // namespace resume
