// GG Extras: the mouse aim assist (Weapons page) and the Realism page: recoil, weapon sway, health regeneration, harder
// falls and vehicle damage that affects driving. Included by gg_extras.cpp, inside its namespace, after gg_shots.inc.
//
// The arithmetic is gg_feel_math.h (no game calls, tested by test/feel_math_test.cpp); this file reads the game through
// natives and hands the answers over. The view is only ever turned through larp's look_assist (GG Engine version 4),
// which holds every turn to a small angle and does nothing while the mouse does not turn the camera (menus, the map,
// the weapon wheel, a controller). No native sets the gameplay camera's direction in this game build.
//
// Cost: with every switch off, the tick is one bool (g_feelOn in everyFrame). On, a few natives a frame and a scan of
// the nearby peds eight times a second; nothing here allocates.

namespace feel = ggfeel;

constexpr int kAimMax = 12;         // candidates kept from one scan
constexpr int kAimLook = 64;        // nearby peds looked at in one scan
constexpr float kAimScanSecs = 0.12f;
constexpr float kFeelSlowSecs = 0.5f;
constexpr float kAimChest = 0.3f;   // metres above a ped's position: where the assist aims

const char* const kWhyLook = "Needs a newer LarpCity: this larp.exe has no look assist (GG Engine version 4).";
const char* const kWhyNative = "A native this needs is missing in this game build.";

struct FeelRt {
    const char* why[kFlagCount] = {};  // why a switch can't work (null: it can); set when the rows are made
    const char* whyRegen = nullptr;
    bool hasAimCam = false, hasFreeAim = false, hasDucking = false, hasSwimming = false, hasSteer = false;
    bool hasEngineHealth = false, hasBodyHealth = false, hasPlayerIndex = false;
    double freq = 0.0;
    LONGLONG last = 0;
    bool haveClock = false;
    float scanIn = 0.f;  // seconds until the next scan of the nearby peds
    float slowIn = 0.f;  // and until the next feelSlow
    int player = 0;
    // aim assist
    Entity cand[kAimMax];
    feel::AimCandidate pos[kAimMax];
    int count = 0;
    Entity target;
    float ramp = 0.f;
    float engaged = 0.f;  // seconds of play the read-out still shows the assist as acting (aim_range.inl counts down)
    // recoil and sway
    feel::RecoilState recoil;
    feel::SwayState sway;
    feel::Rng rng;
    int weaponClass = feel::kNoRecoil;
    bool crouched = false;
    // harder falls
    feel::FallState fall;
    Vec3 lastPos;
    bool haveLast = false;
    // vehicle damage
    feel::StallState stall;
    Entity car;
    int side = 0;
    bool cut = false;
    float engine = 1000.f;
} g_feel;

bool feelCan(int f) { return g_on[f] && !g_feel.why[f]; }

void feelAny() {
    g_feelOn = feelCan(kAimSlow) || feelCan(kAimPull) || feelCan(kRecoil) || feelCan(kSway) || feelCan(kHardFalls) ||
               feelCan(kCarDamage) || (g_picked[kRegen] != 0 && !g_feel.whyRegen);
    if (!g_feelOn) {
        g_feel.haveClock = false;
        g_feel.slowIn = g_feel.scanIn = 0.f;  // switched on again: both right away
    }
}

feel::V3 v3(const Vec3& v) { return feel::V3{v.x, v.y, v.z}; }

// The vehicle the damage switch has its hands on: straight steering and a running engine again.
void carRelease() {
    if (exists(g_feel.car)) {
        if (g_feel.hasSteer && g_feel.side != 0) n::SET_VEHICLE_STEER_BIAS(g_feel.car, 0.f);
        if (g_feel.cut) n::SET_VEHICLE_ENGINE_ON(g_feel.car, true);
    }
    g_feel.car = Entity{};
    g_feel.side = 0;
    g_feel.cut = false;
    g_feel.stall = feel::StallState{};
    g_feel.engine = 1000.f;
}

void aimDrop() {
    g_feel.target = Entity{};
    g_feel.count = 0;
    g_feel.ramp = 0.f;
}

// Nothing may act now (a menu, a cutscene, loading, dead, photo mode): forget what was under way, so nothing left over
// is applied when play goes on.
void feelRest() {
    aimDrop();
    g_feel.recoil = feel::RecoilState{};
    g_feel.sway = feel::SwayState{};
    feel::fallReset(g_feel.fall);
    g_feel.haveLast = false;
    if (g_feel.cut && exists(g_feel.car)) n::SET_VEHICLE_ENGINE_ON(g_feel.car, true);
    g_feel.cut = false;
    g_feel.stall = feel::StallState{};
}

// A switch of this file went on or off (p may be no ped at all: GG Extras switched off while loading).
void feelSwitched(int f, bool on, const Entity&) {
    switch (f) {
    case kAimSlow:
    case kAimPull: if (!on) aimDrop(); break;
    case kRecoil: g_feel.recoil = feel::RecoilState{}; break;
    case kSway: g_feel.sway = feel::SwayState{}; break;
    case kHardFalls:
        feel::fallReset(g_feel.fall);
        g_feel.haveLast = false;
        break;
    case kCarDamage: if (!on) carRelease(); break;
    default: break;
    }
    feelAny();
}

void feelRegen(int v) {
    if (v == 0 && !g_feel.whyRegen) n::SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER(g_feel.player, 1.0f);
    feelAny();
}

int weaponClassOf(uint32_t group) {
    struct Group {
        uint32_t hash;
        int cls;
    };
    static constexpr Group kGroups[] = {
        {n::joaat("GROUP_PISTOL"), feel::kPistol},     {n::joaat("GROUP_REVOLVER"), feel::kRevolver},
        {n::joaat("GROUP_SMG"), feel::kSmg},           {n::joaat("GROUP_RIFLE"), feel::kRifle},
        {n::joaat("GROUP_REPEATER"), feel::kRepeater}, {n::joaat("GROUP_MG"), feel::kMg},
        {n::joaat("GROUP_SHOTGUN"), feel::kShotgun},   {n::joaat("GROUP_SNIPER"), feel::kSniper},
        {n::joaat("GROUP_HEAVY"), feel::kHeavy},       {n::joaat("GROUP_THROWN"), feel::kNoRecoil},
        {n::joaat("GROUP_MELEE"), feel::kNoRecoil},
    };
    if (group == 0) return feel::kNoRecoil;
    for (const Group& g : kGroups)
        if (g.hash == group) return g.cls;
    return feel::kOtherGun;
}
void readWeapon(const Entity& p) {
    const uint32_t weapon = n::GET_CURRENT_PED_WEAPON(p);
    g_feel.weaponClass = weapon ? weaponClassOf(n::GET_WEAPONTYPE_GROUP(weapon)) : feel::kNoRecoil;
}

// Memory the game says is there to read (its nearby-peds array is read in place, as Kerosene's scan does).
bool readable(uint64_t at, size_t len) {
    if (at < 0x10000 || at + len < at) return false;
    MEMORY_BASIC_INFORMATION mi;
    for (uint64_t q = at & ~uint64_t(0xFFF); q < at + len; q += 0x1000) {
        if (!VirtualQuery(reinterpret_cast<const void*>(q), &mi, sizeof mi) || mi.State != MEM_COMMIT ||
            (mi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) || !(mi.Protect & 0xEE))
            return false;
    }
    return true;
}

// Is the way from the camera to `at` (on `who`) clear? A probe that did not run counts as blocked.
bool clearLine(const Vec3& cam, const Vec3& at, const Entity& who, const Entity& ignore) {
    bool hit = false;
    Vec3 end;
    Entity met;
    if (!n::LOS_PROBE(cam, at, ignore, &hit, &end, &met)) return false;
    if (!hit || met == who) return true;
    return finite3(end.x, end.y, end.z) && dist3(end, at) < 0.8f;
}

// The aim assist's sliders as they are now (larp's thread writes them): applied from the next frame on.
feel::AimTune aimTuneNow() {
    return feel::aimTune(g_slide[sAimSlow].load(), g_slide[sAimPull].load(), g_slide[sAimCone].load(), g_slide[sAimRange].load());
}

// The peds near the crosshair that are fighting the player (on the aim test range: anyone), and the one the assist
// works on.
void aimScan(const Entity& p, const Entity& car, const Vec3& cam, feel::Angles look, const feel::AimTune& tune) {
    const bool anyone = range::here();
    const Entity held = g_feel.target;
    g_feel.count = 0;
    alignas(16) uint64_t buf[8] = {};
    n::GET_PED_NEARBY_PEDS(p, buf);
    const uint64_t arr = buf[0];
    // The game's array: its count in the third cell, 16-byte entity references from the sixth (Kerosene's layout).
    if (readable(arr, 0x30)) {
        const uint64_t* q = reinterpret_cast<const uint64_t*>(arr);
        uint64_t count = q[2];
        if (count > uint64_t(kAimLook)) count = uint64_t(kAimLook);
        if (count && readable(arr + 0x28, size_t(count) * 16)) {
            for (uint64_t i = 0; i < count && g_feel.count < kAimMax; ++i) {
                Entity e;
                e.a = q[5 + i * 2];
                e.b = q[6 + i * 2];
                if (!e.valid() || e == p || !n::DOES_ENTITY_EXIST(e)) continue;
                Vec3 at = n::GET_ENTITY_COORDS(e);
                at.z += kAimChest;
                // Most peds are outside the cone or the range: they cost the two natives above and no more.
                if (!feel::aimInReach(feel::aimOffset(v3(cam), look, v3(at)), tune)) continue;
                if (!n::IS_ENTITY_A_PED(e) || n::IS_ENTITY_DEAD(e) || n::IS_PED_A_PLAYER(e) || !(anyone || n::IS_PED_IN_COMBAT(e, p)))
                    continue;
                g_feel.cand[g_feel.count] = e;
                g_feel.pos[g_feel.count].pos = v3(at);
                g_feel.pos[g_feel.count].valid = true;
                ++g_feel.count;
            }
        }
    }
    int current = -1;
    for (int i = 0; i < g_feel.count; ++i)
        if (g_feel.cand[i] == held) current = i;
    Entity chosen;
    for (int tries = 0; tries < 3; ++tries) {  // a blocked target is ruled out and the next best tried
        const int i = feel::aimChoose(v3(cam), look, g_feel.pos, g_feel.count, tune.cone, current, tune.reach);
        if (i < 0) break;
        const feel::V3& at = g_feel.pos[i].pos;
        if (clearLine(cam, vec(at.x, at.y, at.z), g_feel.cand[i], car.valid() ? car : p)) {
            chosen = g_feel.cand[i];
            break;
        }
        g_feel.pos[i].valid = false;
        if (i == current) current = -1;
    }
    if (chosen != held) g_feel.ramp = 0.f;
    g_feel.target = chosen;
}

void feelSlow(const Entity& p);

// The frame's length: Kerosene's own (its tick says it), or measured here if it gives none.
float feelFrame() {
    if (g_tickDt > 0.0 && std::isfinite(g_tickDt)) {
        g_feel.haveClock = false;
        return feel::frame(float(g_tickDt));
    }
    LARGE_INTEGER c;
    QueryPerformanceCounter(&c);
    if (g_feel.freq <= 0.0) {
        LARGE_INTEGER f;
        QueryPerformanceFrequency(&f);
        g_feel.freq = f.QuadPart > 0 ? double(f.QuadPart) : 1.0;
    }
    const float dt = g_feel.haveClock ? float(double(c.QuadPart - g_feel.last) / g_feel.freq) : 0.f;
    g_feel.last = c.QuadPart;
    g_feel.haveClock = true;
    return feel::frame(dt);
}

// Script tick, every frame, while any switch of this file is on (p exists).
void feelTick(const Entity& p) {
    const float dt = feelFrame();
    g_feel.slowIn -= dt;
    if (g_feel.slowIn <= 0.f) {
        g_feel.slowIn = kFeelSlowSecs;
        feelSlow(p);
    }
    if (n::IS_ENTITY_DEAD(p) || worldHeld() || g_busy || menusOpen() || !n::IS_GAMEPLAY_CAM_RENDERING() ||
        !n::IS_SCREEN_FADED_IN()) {
        return feelRest();
    }
    if (dt <= 0.f) return;
    const Entity car = vehicleOf(p);
    const bool onFoot = !car.valid();

    float speed = -1.f;
    auto moving = [&]() {
        if (speed < 0.f) speed = onFoot ? n::GET_ENTITY_SPEED(p) : 0.f;
        return speed;
    };

    // ---- harder falls
    if (feelCan(kHardFalls)) {
        if (!onFoot || g_on[kGod] || g_watch.on) {
            feel::fallReset(g_feel.fall);
            g_feel.haveLast = false;
        } else {
            const Vec3 at = n::GET_ENTITY_COORDS(p);
            // Moved further than anyone falls in a frame: a teleport (the game's own, or another mod's), not a fall.
            if (g_feel.haveLast && (std::fabs(at.x - g_feel.lastPos.x) > 25.f || std::fabs(at.y - g_feel.lastPos.y) > 25.f))
                feel::fallReset(g_feel.fall);
            g_feel.lastPos = at;
            g_feel.haveLast = true;
            const float drop = feel::fallStep(g_feel.fall, n::IS_ENTITY_IN_AIR(p), at.z);
            if (drop > feel::kFallSafe && !(g_feel.hasSwimming && n::IS_PED_SWIMMING(p))) {
                const int hp = n::GET_ENTITY_HEALTH(p);
                const int left = feel::fallHealth(hp, n::GET_ENTITY_MAX_HEALTH(p), drop);
                if (left < hp) n::SET_ENTITY_HEALTH(p, left);
            }
        }
    }

    // ---- vehicle damage: a badly damaged engine cuts out for a moment (the steering pull is set in feelSlow)
    if (feelCan(kCarDamage)) {
        if (car != g_feel.car) {
            carRelease();
            g_feel.car = car;
            if (car.valid()) g_feel.side = (g_feel.rng.next() & 1) ? 1 : -1;
        }
        if (car.valid() && g_feel.hasEngineHealth) {
            const int ev = feel::stallStep(g_feel.stall, g_feel.engine, dt, g_feel.rng.unit01(), g_feel.rng.unit01());
            if (ev == feel::kStallCut) {
                n::SET_VEHICLE_ENGINE_ON(car, false);
                g_feel.cut = true;
            } else if (ev == feel::kStallRestart) {
                n::SET_VEHICLE_ENGINE_ON(car, true);
                g_feel.cut = false;
            }
        }
    }

    // ---- the view: aim assist, recoil, sway
    const bool aimOn = feelCan(kAimSlow) || feelCan(kAimPull);
    const bool recoilOn = feelCan(kRecoil), swayOn = feelCan(kSway);
    if (!aimOn && !recoilOn && !swayOn) return;
    const bool aiming = (g_feel.hasAimCam && n::IS_AIM_CAM_ACTIVE()) || (g_feel.hasFreeAim && n::IS_PLAYER_FREE_AIMING(g_feel.player));
    float scale = 1.f;
    feel::Turn turn{0.f, 0.f};
    bool assisting = false;  // the aim assist asks something of the look this frame

    if (aimOn && (onFoot || aiming)) {  // in a vehicle only while aiming
        const feel::AimTune tune = aimTuneNow();
        const Vec3 cam = n::GET_GAMEPLAY_CAM_COORD(), rot = n::GET_GAMEPLAY_CAM_ROT();
        const float k = rotIsDegrees() ? feel::kRad : 1.f;
        const feel::Angles look{rot.z * k, rot.x * k};
        g_feel.scanIn -= dt;
        if (g_feel.scanIn <= 0.f) {
            g_feel.scanIn = kAimScanSecs;
            aimScan(p, car, cam, look, tune);
        }
        if (g_feel.target.valid()) {
            if (!n::DOES_ENTITY_EXIST(g_feel.target) || n::IS_ENTITY_DEAD(g_feel.target)) {
                aimDrop();
            } else {
                Vec3 at = n::GET_ENTITY_COORDS(g_feel.target);
                at.z += kAimChest;
                const feel::AimOffset o = feel::aimOffset(v3(cam), look, v3(at));
                g_feel.ramp = feel::aimRamp(g_feel.ramp, dt);
                if (feel::aimInReach(o, tune)) {  // a held target that walked out of range is let go at the next scan
                    if (feelCan(kAimSlow)) scale = feel::aimLookScale(tune.slow, feel::aimCloseness(o, tune.cone));
                    if (feelCan(kAimPull) && aiming) turn = feel::aimPull(o, look, tune.cone, tune.pull, g_feel.ramp, dt);
                }
                assisting = scale < 1.f || turn.yaw != 0.f || turn.pitch != 0.f;
            }
        }
    } else if (g_feel.target.valid()) {
        aimDrop();
    }

    if (recoilOn) {
        if (n::IS_PED_SHOOTING(p)) {
            if (g_feel.weaponClass == feel::kNoRecoil) readWeapon(p);  // drawn since the last look at it
            feel::recoilShot(g_feel.recoil, g_feel.weaponClass, g_slide[sRecoil].load(),
                             feel::recoilStance(moving(), g_feel.crouched, aiming), g_feel.rng.signedUnit());
        }
        if (!feel::recoilIdle(g_feel.recoil)) {
            const feel::Turn r = feel::recoilStep(g_feel.recoil, dt);
            turn.yaw += r.yaw;
            turn.pitch += r.pitch;
        } else {
            feel::recoilStep(g_feel.recoil, dt);  // only its clock since the last shot
        }
    }
    if (swayOn) {
        const bool on = aiming && onFoot;
        if (on || !feel::swayIdle(g_feel.sway)) {
            const feel::Turn s = feel::swayStep(g_feel.sway, dt, on, on ? moving() : 0.f, g_feel.crouched);
            turn.yaw += s.yaw;
            turn.pitch += s.pitch;
        }
    }
    if (scale < 1.f || turn.yaw != 0.f || turn.pitch != 0.f) {
        if (g_gg->look_assist(scale, turn.yaw, turn.pitch) && assisting) g_feel.engaged = 0.3f;
    }
}

// Every half second of play while any switch of this file is on: what changes slowly, and what the game may set
// back.
void feelSlow(const Entity& p) {
    if (g_feel.hasPlayerIndex) g_feel.player = n::GET_PLAYER_INDEX();
    if (g_picked[kRegen] != 0 && !g_feel.whyRegen)
        n::SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER(g_feel.player, g_picked[kRegen] == 1 ? 0.5f : 0.f);
    if (n::IS_ENTITY_DEAD(p)) return;
    if (feelCan(kRecoil)) readWeapon(p);
    if (feelCan(kRecoil) || feelCan(kSway)) g_feel.crouched = g_feel.hasDucking && n::IS_PED_DUCKING(p);
    if (feelCan(kCarDamage) && exists(g_feel.car)) {
        if (g_feel.hasEngineHealth) g_feel.engine = n::GET_VEHICLE_ENGINE_HEALTH(g_feel.car);
        if (g_feel.hasSteer && g_feel.hasBodyHealth)
            n::SET_VEHICLE_STEER_BIAS(g_feel.car, feel::steerPull(n::GET_VEHICLE_BODY_HEALTH(g_feel.car), g_feel.side));
        if (g_feel.cut) n::SET_VEHICLE_ENGINE_ON(g_feel.car, false);  // the game starts it again when you accelerate
    }
}

// ---- rows ---------------------------------------------------------------------------------------------------------
bool feelHas(std::initializer_list<uint64_t> ids) {
    for (const uint64_t i : ids)
        if (!nativeExists(i)) return false;
    return true;
}
void feelGrey(int32_t ctl, const char* why) {
    if (ctl >= 0 && why && g_gg->version >= 3 && GG_HAS(g_gg, set_disabled) && g_gg->set_disabled) g_gg->set_disabled(ctl, why);
}
void feelFlag(int f, const char* why, const char* label, const char* about) {
    g_feel.why[f] = why;
    flagRow(f, label, about);
    feelGrey(g_flagCtl[f], why);
}
void slideRow(int s, const char* why, const char* label, const char* about, float lo, float hi, float step) {
    g_slideCtl[s] = g_gg->add_slider(g_mod, label, about, lo, hi, step, kSlideDefault[s], onGgSlide, tag(s));
    if (g_slideCtl[s] >= 0) {
        const float v = g_gg->get_value(g_slideCtl[s]);
        if (std::isfinite(v) && v >= lo && v <= hi) g_slide[s].store(v);
    }
    feelGrey(g_slideCtl[s], why);
}

// What this larp and this game build offer, found once when the rows are made.
const char* feelWhyLook() {
    return (g_gg->version >= 4 && GG_HAS(g_gg, look_assist) && g_gg->look_assist) ? nullptr : kWhyLook;
}
void feelCheck() {
    namespace id = gg::n::id;
    g_feel.hasAimCam = nativeExists(id::IS_AIM_CAM_ACTIVE) != FALSE;
    g_feel.hasFreeAim = feelHas({id::IS_PLAYER_FREE_AIMING, id::GET_PLAYER_INDEX});
    g_feel.hasPlayerIndex = nativeExists(id::GET_PLAYER_INDEX) != FALSE;
    g_feel.hasDucking = nativeExists(id::IS_PED_DUCKING) != FALSE;
    g_feel.hasSwimming = nativeExists(id::IS_PED_SWIMMING) != FALSE;
    g_feel.hasSteer = nativeExists(id::SET_VEHICLE_STEER_BIAS) != FALSE;
    g_feel.hasEngineHealth = nativeExists(id::GET_VEHICLE_ENGINE_HEALTH) != FALSE;
    g_feel.hasBodyHealth = nativeExists(id::GET_VEHICLE_BODY_HEALTH) != FALSE;
}

// On the Weapons page.
void feelWeaponRows() {
    namespace id = gg::n::id;
    feelCheck();
    const bool view = feelHas({id::IS_GAMEPLAY_CAM_RENDERING, id::GET_GAMEPLAY_CAM_COORD, id::GET_GAMEPLAY_CAM_ROT});
    const bool scan = view && feelHas({id::GET_PED_NEARBY_PEDS, id::IS_PED_IN_COMBAT, id::IS_PED_A_PLAYER, id::LOS_PROBE,
                                       id::GET_SHAPE_TEST_RESULT});
    const char* look = feelWhyLook();
    const char* aim = look ? look : (scan ? nullptr : kWhyNative);
    const char* pull = aim ? aim : ((g_feel.hasAimCam || g_feel.hasFreeAim) ? nullptr : kWhyNative);
    feelFlag(kAimSlow, aim, "Aim assist: slow near targets",
             "EXP, mouse only: the look slows a little while the crosshair is near someone who is fighting you. It never "
             "locks on. In a vehicle only while you aim.");
    feelFlag(kAimPull, pull, "Aim assist: soft pull",
             "EXP, mouse only: while you hold aim, the crosshair drifts gently towards the nearest attacker inside the "
             "cone that you can see. It never snaps.");
    slideRow(sAimSlow, aim, "Aim slowdown strength",
             "How much the look slows on a target: 0.5 to 78 % of its speed, 1 to 55 %. Takes effect at once.",
             feel::kTuneStrengthMin, feel::kTuneStrengthMax, 0.05f);
    slideRow(sAimPull, pull, "Aim pull strength",
             "How firmly the pull draws: 0.5 up to 7 degrees a second, 1 up to 14. Takes effect at once.",
             feel::kTuneStrengthMin, feel::kTuneStrengthMax, 0.05f);
    slideRow(sAimCone, aim, "Aim assist cone", "Degrees around the crosshair in which the assist works.", feel::kTuneConeMin,
             feel::kTuneConeMax, 0.5f);
    slideRow(sAimRange, aim, "Aim assist range", "Metres: nobody further away is assisted (80 at most).", feel::kTuneReachMin,
             feel::kTuneReachMax, 5.f);
    range::rows(aim);
}

// The Realism page.
void feelRealismRows() {
    namespace id = gg::n::id;
    const char* look = feelWhyLook();
    const bool play = feelHas({id::IS_GAMEPLAY_CAM_RENDERING});
    const char* recoil = look ? look
                              : (play && feelHas({id::IS_PED_SHOOTING, id::GET_CURRENT_PED_WEAPON, id::GET_WEAPONTYPE_GROUP})
                                     ? nullptr
                                     : kWhyNative);
    const char* sway = look ? look : (play && (g_feel.hasAimCam || g_feel.hasFreeAim) ? nullptr : kWhyNative);
    feelFlag(kRecoil, recoil, "Recoil",
             "EXP, mouse only: each shot kicks the view up and a little sideways, by weapon class, and it comes part of "
             "the way back. Stronger while you move, weaker crouched or aiming.");
    slideRow(sRecoil, recoil, "Recoil amount", "1 is normal, 2 is double.", 0.25f, 2.f, 0.05f);
    feelFlag(kSway, sway, "Weapon sway",
             "EXP, mouse only: the view sways a little while you aim on foot, more while you move, less crouched.");
    g_feel.whyRegen = feelHas({id::SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER, id::GET_PLAYER_INDEX}) ? nullptr : kWhyNative;
    pickRow(kRegen, "Health regeneration", "EXP: how fast your health comes back on its own.", kRegenNames);
    feelGrey(g_pickCtl[kRegen], g_feel.whyRegen);
    feelFlag(kHardFalls, play && feelHas({id::IS_ENTITY_IN_AIR, id::GET_ENTITY_HEALTH}) ? nullptr : kWhyNative, "Harder falls",
             "EXP: a drop of more than 3.5 m costs extra health, and 14 m or more is deadly. Not in water, not with God "
             "mode.");
    feelFlag(kCarDamage, play && (g_feel.hasEngineHealth || (g_feel.hasSteer && g_feel.hasBodyHealth)) ? nullptr : kWhyNative,
             "Damage affects driving",
             "EXP: a badly damaged engine cuts out for a second or two now and then, and a battered body pulls the "
             "steering to one side. Repair the vehicle to cure it.");
    feelAny();
}
