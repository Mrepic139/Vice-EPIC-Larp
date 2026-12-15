// GG Extras: the arithmetic of the aim assist, the recoil and the Realism page, with no game calls in it, so
// test/feel_math_test.cpp can run it on any machine. realism.inl feeds it what the natives say and hands its answers to
// larp's look_assist (GG Engine version 4).
//
// Angles are radians. Yaw grows to the left (counter-clockwise seen from above, the game's heading), pitch grows
// upwards; the world is z up, and yaw 0 looks along +y. Nothing here allocates, and every function gives a harmless
// answer (no turn, full look speed, no damage) for input that is not finite.
#pragma once

#include <cmath>
#include <cstdint>

namespace ggfeel {

constexpr float kPi = 3.14159265358979f;
constexpr float kRad = kPi / 180.f;  // one degree

struct V3 {
    float x, y, z;
};
struct Angles {
    float yaw, pitch;
};
// A turn of the camera for one frame.
struct Turn {
    float yaw, pitch;
};

inline bool ok(float v) { return std::isfinite(v); }
inline bool ok(const V3& v) { return ok(v.x) && ok(v.y) && ok(v.z); }
inline float clampf(float v, float lo, float hi) { return v < lo ? lo : (v > hi ? hi : v); }
// A unit value: 0 for anything not finite.
inline float unit(float v) { return ok(v) ? clampf(v, 0.f, 1.f) : 0.f; }
// An angle brought into (-pi, pi].
inline float wrapPi(float a) {
    if (!ok(a)) return 0.f;
    a = std::fmod(a, 2.f * kPi);
    if (a > kPi) a -= 2.f * kPi;
    if (a <= -kPi) a += 2.f * kPi;
    return a;
}
// A frame's length, as the steps below take it: 0 for a bad one, and a hitch counts as 0.1 s at most.
inline float frame(float dt) { return ok(dt) && dt > 0.f ? (dt > 0.1f ? 0.1f : dt) : 0.f; }
// The share of a distance covered in dt when closing it at `rate` per second (0 to just under 1).
inline float approach(float dt, float rate) {
    dt = frame(dt);
    if (!(rate > 0.f) || !ok(rate) || dt <= 0.f) return 0.f;
    return 1.f - std::exp(-rate * dt);
}
inline float smooth(float t) {
    t = unit(t);
    return t * t * (3.f - 2.f * t);
}

// The direction a rotation looks along, and back.
inline V3 dirOf(Angles a) {
    const float c = std::cos(a.pitch);
    return V3{-std::sin(a.yaw) * c, std::cos(a.yaw) * c, std::sin(a.pitch)};
}
inline Angles anglesOf(V3 d) { return Angles{std::atan2(-d.x, d.y), std::atan2(d.z, std::sqrt(d.x * d.x + d.y * d.y))}; }

// ---- aim assist ---------------------------------------------------------------------------------------------------
constexpr float kAimNear = 1.5f;   // metres: nothing closer is assisted (the view would swing)
constexpr float kAimFar = 80.f;    // nor anything further
constexpr float kAimBody = 0.28f;  // metres: a target's half width; the crosshair inside it is on target
constexpr float kAimMaxSlow = 0.45f;         // at full strength the look slows to 55 % on a target
constexpr float kAimPullRate = 3.5f;         // per second, at full strength: the share of the gap closed
constexpr float kAimPullSpeed = 14.f * kRad; // per second, at full strength: the pull is never faster
constexpr float kAimRampSecs = 0.3f;         // a new target's pull fades in over this
constexpr float kAimKeep = 0.75f;            // another target must score this much better to take over

// Where a point is, seen from the camera.
struct AimOffset {
    float yaw = 0.f, pitch = 0.f;  // from the crosshair to the point
    float angle = 0.f;             // the angle between them
    float dist = 0.f;
    bool valid = false;            // false: too near, too far, or not a number
};
inline AimOffset aimOffset(V3 cam, Angles look, V3 point) {
    AimOffset o;
    if (!ok(cam) || !ok(point) || !ok(look.yaw) || !ok(look.pitch)) return o;
    const V3 d{point.x - cam.x, point.y - cam.y, point.z - cam.z};
    const float dist = std::sqrt(d.x * d.x + d.y * d.y + d.z * d.z);
    if (!ok(dist) || dist < kAimNear || dist > kAimFar) return o;
    const Angles to = anglesOf(d);
    const V3 f = dirOf(look);
    // From the cross and the dot product: exact for the small angles this is about, where acos is not.
    const V3 x{f.y * d.z - f.z * d.y, f.z * d.x - f.x * d.z, f.x * d.y - f.y * d.x};
    o.yaw = wrapPi(to.yaw - look.yaw);
    o.pitch = to.pitch - look.pitch;
    o.angle = std::atan2(std::sqrt(x.x * x.x + x.y * x.y + x.z * x.z), f.x * d.x + f.y * d.y + f.z * d.z);
    o.dist = dist;
    o.valid = ok(o.yaw) && ok(o.pitch) && ok(o.angle);
    return o;
}
// The angle a target's body covers from the crosshair's point of view.
inline float aimBody(float dist) { return dist > 0.f && ok(dist) ? std::atan(kAimBody / dist) : 0.f; }
// The cone test: the half angle of the cone is `cone`.
inline bool inCone(const AimOffset& o, float cone) { return o.valid && ok(cone) && cone > 0.f && o.angle <= cone; }
// How good a target is, lower is better: the angle from the crosshair, with a little for distance, so of two
// targets equally near the crosshair the closer one wins.
inline float aimScore(const AimOffset& o) { return o.angle + o.dist * (0.02f * kRad); }
// 1 with the crosshair on the target, falling smoothly to 0 at the cone's edge.
inline float aimCloseness(const AimOffset& o, float cone) {
    if (!inCone(o, cone)) return 0.f;
    const float body = aimBody(o.dist);
    if (o.angle <= body) return 1.f;
    if (cone <= body) return 0.f;
    return 1.f - smooth((o.angle - body) / (cone - body));
}

struct AimCandidate {
    V3 pos{0.f, 0.f, 0.f};
    bool valid = false;  // alive, hostile, and not ruled out (no line of sight)
};
// The target choice: the best-scoring valid candidate inside the cone and within `reach` metres, or -1. The current
// target (an index, or -1) is kept unless another scores clearly better (kAimKeep), so the assist does not flip
// between two targets.
inline int aimChoose(V3 cam, Angles look, const AimCandidate* c, int n, float cone, int current, float reach = kAimFar) {
    int best = -1;
    float bestScore = 0.f;
    float curScore = -1.f;
    for (int i = 0; c && i < n; ++i) {
        if (!c[i].valid) continue;
        const AimOffset o = aimOffset(cam, look, c[i].pos);
        if (!inCone(o, cone) || !(o.dist <= reach)) continue;
        const float s = aimScore(o);
        if (i == current) curScore = s;
        if (best < 0 || s < bestScore) {
            best = i;
            bestScore = s;
        }
    }
    if (curScore >= 0.f && best != current && bestScore > curScore * kAimKeep) return current;
    return best;
}

// The look speed near a target: 1 (untouched) to 1 - kAimMaxSlow.
inline float aimLookScale(float strength, float closeness) { return 1.f - kAimMaxSlow * unit(strength) * unit(closeness); }

// A new target's fade-in, 0 to 1.
inline float aimRamp(float ramp, float dt) { return unit(unit(ramp) + frame(dt) / kAimRampSecs); }

// The soft pull towards a target for this frame. It closes a share of the gap to the target's body, is held to
// kAimPullSpeed, never passes the body's edge (no overshoot, no jitter on target), and is nothing outside the cone.
inline Turn aimPull(const AimOffset& o, Angles look, float cone, float strength, float ramp, float dt) {
    Turn t{0.f, 0.f};
    strength = unit(strength);
    dt = frame(dt);
    if (!inCone(o, cone) || strength <= 0.f || dt <= 0.f) return t;
    const float gap = o.angle - aimBody(o.dist);
    if (gap <= 0.f) return t;
    const float weight = (0.35f + 0.65f * aimCloseness(o, cone)) * smooth(ramp);
    float step = gap * approach(dt, kAimPullRate * strength) * weight;
    const float most = kAimPullSpeed * strength * dt;
    if (step > most) step = most;
    if (step > gap) step = gap;
    // Along the line from the crosshair to the target, on the view's own plane.
    const float c = std::cos(look.pitch);
    const float cs = ok(c) && c > 0.2f ? c : 0.2f;
    const float u = o.yaw * cs, v = o.pitch;
    const float len = std::sqrt(u * u + v * v);
    if (!ok(len) || len < 1e-6f) return t;
    t.yaw = step * (u / len) / cs;
    t.pitch = step * (v / len);
    return t;
}

// ---- the tuning sliders (1.4.0) -----------------------------------------------------------------------------------
// F9's aim assist sliders, as the assist takes them. Each value is held to the range its slider offers, and one that
// is not a number is the slider's default, so no kept value can ask for more than the assist's own limits: the look
// slows to 55 % at the most (kAimMaxSlow; larp's look_assist would allow 25 %), and the pull turns 14 degrees a second
// at the most (kAimPullSpeed: 1.4 degrees in the longest frame counted, under look_assist's 0.03 radians a look).
constexpr float kTuneStrengthMin = 0.1f, kTuneStrengthMax = 1.f, kTuneStrengthDefault = 0.5f;
constexpr float kTuneConeMin = 2.f, kTuneConeMax = 12.f, kTuneConeDefault = 6.f;    // degrees
constexpr float kTuneReachMin = 10.f, kTuneReachMax = kAimFar, kTuneReachDefault = kAimFar;  // metres
constexpr float kLookAssistMinScale = 0.25f;  // larp's look_assist: the slowest look it takes
constexpr float kLookAssistMaxTurn = 0.03f;   // and the largest turn, each way, per look (radians)

struct AimTune {
    float slow = kTuneStrengthDefault;     // the slowdown's strength, 0.1 to 1
    float pull = kTuneStrengthDefault;     // the pull's strength, 0.1 to 1
    float cone = kTuneConeDefault * kRad;  // the cone's half angle, radians
    float reach = kTuneReachDefault;       // metres: nothing further away is assisted
};
inline float tuneValue(float v, float lo, float hi, float def) { return ok(v) ? clampf(v, lo, hi) : def; }
// The sliders as they read (strengths, the cone in degrees, the range in metres) into what the assist uses.
inline AimTune aimTune(float slow, float pull, float coneDeg, float reachM) {
    AimTune t;
    t.slow = tuneValue(slow, kTuneStrengthMin, kTuneStrengthMax, kTuneStrengthDefault);
    t.pull = tuneValue(pull, kTuneStrengthMin, kTuneStrengthMax, kTuneStrengthDefault);
    t.cone = tuneValue(coneDeg, kTuneConeMin, kTuneConeMax, kTuneConeDefault) * kRad;
    t.reach = tuneValue(reachM, kTuneReachMin, kTuneReachMax, kTuneReachDefault);
    return t;
}
// What a tune does at its strongest, for the read-out: the look speed with the crosshair on a target (1 is normal)
// and the fastest the pull turns (radians a second).
inline float aimTuneSlowest(const AimTune& t) { return aimLookScale(t.slow, 1.f); }
inline float aimTunePullSpeed(const AimTune& t) { return kAimPullSpeed * unit(t.pull); }
// Whether the assist works on a point at this offset with this tune: inside the cone and within the range.
inline bool aimInReach(const AimOffset& o, const AimTune& t) { return inCone(o, t.cone) && o.dist <= t.reach; }

// ---- recoil -------------------------------------------------------------------------------------------------------
enum WeaponClass : int {
    kNoRecoil,  // unarmed, melee, thrown
    kPistol, kRevolver, kSmg, kRifle, kRepeater, kMg, kShotgun, kSniper, kHeavy,
    kOtherGun,  // a gun of a class this table does not know
    kWeaponClassCount
};
struct RecoilProfile {
    float kick;     // radians up per shot
    float drift;    // radians sideways per shot, at most (either way)
    float gap;      // seconds: shots closer together than this are one (the game reports a shot over several frames)
    float recover;  // the share of the kick the view comes back from on its own
};
inline RecoilProfile recoilProfile(int c) {
    switch (c) {
    case kPistol: return {0.55f * kRad, 0.16f * kRad, 0.09f, 0.70f};
    case kRevolver: return {1.10f * kRad, 0.22f * kRad, 0.20f, 0.65f};
    case kSmg: return {0.30f * kRad, 0.20f * kRad, 0.05f, 0.55f};
    case kRifle: return {0.42f * kRad, 0.18f * kRad, 0.06f, 0.55f};
    case kRepeater: return {1.00f * kRad, 0.15f * kRad, 0.30f, 0.70f};
    case kMg: return {0.38f * kRad, 0.26f * kRad, 0.05f, 0.45f};
    case kShotgun: return {1.60f * kRad, 0.35f * kRad, 0.30f, 0.60f};
    case kSniper: return {2.00f * kRad, 0.20f * kRad, 0.50f, 0.75f};
    case kHeavy: return {1.40f * kRad, 0.40f * kRad, 0.40f, 0.50f};
    case kOtherGun: return {0.50f * kRad, 0.18f * kRad, 0.08f, 0.60f};
    default: return {0.f, 0.f, 0.f, 0.f};
    }
}
constexpr float kRecoilSpeedFull = 6.f;       // m/s: moving this fast gives the whole moving penalty
constexpr float kRecoilMoving = 0.5f;         // up to +50 % while moving
constexpr float kRecoilCrouched = 0.75f;
constexpr float kRecoilAiming = 0.85f;
constexpr float kRecoilKickSecs = 0.045f;     // the kick arrives over about this long: fast, not a jump
constexpr float kRecoilWait = 0.12f;          // after the last shot the view starts coming back
constexpr float kRecoilBackSecs = 0.22f;
constexpr float kRecoilMostPending = 4.f * kRad;  // kick not yet shown; more than this is dropped
constexpr float kRecoilMostAmount = 2.f;

// What the stance does to the kick: stronger moving, weaker crouched and weaker aiming down the sights.
inline float recoilStance(float speed, bool crouched, bool aiming) {
    float f = 1.f + kRecoilMoving * unit(ok(speed) ? speed / kRecoilSpeedFull : 0.f);
    if (crouched) f *= kRecoilCrouched;
    if (aiming) f *= kRecoilAiming;
    return f;
}

// A small generator for the sideways drift (xorshift32): no allocation, the same numbers on every machine.
struct Rng {
    uint32_t s = 0x9E3779B9u;
    uint32_t next() {
        if (s == 0) s = 0x9E3779B9u;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        return s;
    }
    float unit01() { return float(next() >> 8) * (1.f / 16777216.f); }  // 0 to just under 1
    float signedUnit() { return unit01() * 2.f - 1.f; }                 // -1 to just under 1
};

struct RecoilState {
    float pendingPitch = 0.f, pendingYaw = 0.f;  // kick not yet given to the camera
    float backPitch = 0.f, backYaw = 0.f;        // what the view still comes back from
    float sinceShot = 1000.f;
};
inline bool recoilIdle(const RecoilState& s) {
    return s.pendingPitch == 0.f && s.pendingYaw == 0.f && s.backPitch == 0.f && s.backYaw == 0.f;
}
// A shot was fired. `amount` is the slider (0 none, 1 normal, 2 double), `stance` recoilStance's answer, `drift` a
// number from -1 to 1. False when it is the same shot still being reported, or nothing recoils.
inline bool recoilShot(RecoilState& s, int weaponClass, float amount, float stance, float drift) {
    const RecoilProfile p = recoilProfile(weaponClass);
    if (!ok(amount) || !ok(stance) || !ok(drift)) return false;
    amount = clampf(amount, 0.f, kRecoilMostAmount);
    if (p.kick <= 0.f || amount <= 0.f || s.sinceShot < p.gap) return false;
    const float f = amount * clampf(stance, 0.f, 2.f);
    const float up = p.kick * f, side = p.drift * f * clampf(drift, -1.f, 1.f);
    s.pendingPitch = clampf(s.pendingPitch + up, 0.f, kRecoilMostPending);
    s.pendingYaw = clampf(s.pendingYaw + side, -kRecoilMostPending, kRecoilMostPending);
    s.backPitch = clampf(s.backPitch + up * p.recover, 0.f, kRecoilMostPending);
    s.backYaw = clampf(s.backYaw + side * p.recover * 0.5f, -kRecoilMostPending, kRecoilMostPending);
    s.sinceShot = 0.f;
    return true;
}
// The camera's turn for this frame: the kick arriving, and once the shooting pauses, the view coming back.
inline Turn recoilStep(RecoilState& s, float dt) {
    Turn t{0.f, 0.f};
    dt = frame(dt);
    if (dt <= 0.f) return t;
    s.sinceShot = s.sinceShot + dt < 1000.f ? s.sinceShot + dt : 1000.f;
    if (recoilIdle(s)) return t;
    const float arrive = approach(dt, 1.f / kRecoilKickSecs);
    t.pitch = s.pendingPitch * arrive;
    t.yaw = s.pendingYaw * arrive;
    s.pendingPitch -= t.pitch;
    s.pendingYaw -= t.yaw;
    if (s.sinceShot >= kRecoilWait) {
        const float back = approach(dt, 1.f / kRecoilBackSecs);
        const float bp = s.backPitch * back, by = s.backYaw * back;
        t.pitch -= bp;
        t.yaw -= by;
        s.backPitch -= bp;
        s.backYaw -= by;
    }
    // What is left too small to see is dropped, so a quiet state costs nothing.
    const float tiny = 0.002f * kRad;
    if (std::fabs(s.pendingPitch) < tiny && std::fabs(s.pendingYaw) < tiny) {
        t.pitch += s.pendingPitch;
        t.yaw += s.pendingYaw;
        s.pendingPitch = s.pendingYaw = 0.f;
        if (std::fabs(s.backPitch) < tiny && std::fabs(s.backYaw) < tiny && s.sinceShot >= kRecoilWait) {
            t.pitch -= s.backPitch;
            t.yaw -= s.backYaw;
            s.backPitch = s.backYaw = 0.f;
        }
    }
    return t;
}

// ---- weapon sway --------------------------------------------------------------------------------------------------
constexpr float kSwayStill = 0.05f * kRad;   // aiming, standing still
constexpr float kSwayMoving = 0.45f * kRad;  // more at kRecoilSpeedFull
constexpr float kSwayCrouched = 0.6f;
constexpr float kSwayMostStep = 3.f * kRad;  // per second: how fast the offset may change

struct SwayState {
    float t = 0.f;
    float yaw = 0.f, pitch = 0.f;  // the offset the camera has now
};
inline bool swayIdle(const SwayState& s) { return s.yaw == 0.f && s.pitch == 0.f; }
// The camera's turn for this frame. The sway is an offset around where the player aims: what it adds it takes
// back, so it never drifts the view away. `on` false brings the offset back to nothing.
inline Turn swayStep(SwayState& s, float dt, bool on, float speed, bool crouched) {
    Turn t{0.f, 0.f};
    dt = frame(dt);
    if (dt <= 0.f || (!on && swayIdle(s))) return t;
    float wantYaw = 0.f, wantPitch = 0.f;
    if (on) {
        s.t = std::fmod(s.t + dt, 1000.f);
        float a = kSwayStill + kSwayMoving * unit(ok(speed) ? speed / kRecoilSpeedFull : 0.f);
        if (crouched) a *= kSwayCrouched;
        wantYaw = a * (0.62f * std::sin(1.7f * s.t) + 0.38f * std::sin(2.9f * s.t + 1.3f));
        wantPitch = a * (0.62f * std::sin(2.3f * s.t + 0.7f) + 0.38f * std::sin(3.7f * s.t));
    }
    const float most = kSwayMostStep * dt;
    t.yaw = clampf(wantYaw - s.yaw, -most, most);
    t.pitch = clampf(wantPitch - s.pitch, -most, most);
    s.yaw += t.yaw;
    s.pitch += t.pitch;
    if (!on && std::fabs(s.yaw) < 1e-5f && std::fabs(s.pitch) < 1e-5f) {
        t.yaw -= s.yaw;
        t.pitch -= s.pitch;
        s.yaw = s.pitch = 0.f;
    }
    return t;
}

// ---- harder falls -------------------------------------------------------------------------------------------------
constexpr float kFallSafe = 3.5f;    // metres: a drop up to here costs nothing extra
constexpr float kFallDeadly = 14.f;  // from here the extra damage is all of the health

struct FallState {
    bool falling = false;
    float top = 0.f;
};
inline void fallReset(FallState& s) { s = FallState{}; }
// Called every frame on foot with whether the player is in the air and their height. Gives the drop in metres on
// the frame they land (0 otherwise): from the highest point of the fall to the landing.
inline float fallStep(FallState& s, bool inAir, float z) {
    if (!ok(z)) {
        fallReset(s);
        return 0.f;
    }
    if (inAir) {
        if (!s.falling || z > s.top) s.top = z;
        s.falling = true;
        return 0.f;
    }
    if (!s.falling) return 0.f;
    const float drop = s.top - z;
    fallReset(s);
    return drop > 0.f ? drop : 0.f;
}
// The share of full health a drop costs on top of the game's own damage: 0 up to kFallSafe, 1 from kFallDeadly.
inline float fallDamage(float drop) {
    if (!ok(drop) || drop <= kFallSafe) return 0.f;
    return unit((drop - kFallSafe) / (kFallDeadly - kFallSafe));
}
// The health left after that drop (never below 0, never above what it was).
inline int fallHealth(int health, int maxHealth, float drop) {
    if (health <= 0 || maxHealth <= 0) return health;
    const float cost = fallDamage(drop) * float(maxHealth);
    const int left = health - int(std::lround(cost));
    return left < 0 ? 0 : (left > health ? health : left);
}

// ---- vehicle damage -----------------------------------------------------------------------------------------------
constexpr float kStallBelow = 400.f;    // engine health (1000 new): under this the engine may cut out
constexpr float kStallWorst = 100.f;    // from here down it cuts out most often
constexpr float kStallPerSec = 0.35f;   // the chance per second at kStallWorst
constexpr float kStallMinSecs = 0.8f, kStallMaxSecs = 2.2f;
constexpr float kStallRest = 3.f;       // seconds the engine runs at least before it may cut out again
constexpr float kPullBelow = 700.f;     // body health (1000 new): under this the steering pulls
constexpr float kPullMost = 0.22f;      // the steering bias with the body wrecked (1 is full lock)

// The chance per second that a damaged engine cuts out.
inline float stallChance(float engineHealth) {
    if (!ok(engineHealth) || engineHealth >= kStallBelow) return 0.f;
    return kStallPerSec * unit((kStallBelow - engineHealth) / (kStallBelow - kStallWorst));
}
struct StallState {
    float off = 0.f;   // seconds the engine stays cut
    float rest = 0.f;  // seconds until it may cut out again
};
enum StallEvent : int { kStallNone, kStallCut, kStallHold, kStallRestart };
// Called every frame in a vehicle. `roll` and `length` are numbers from 0 to 1. Says what to do with the engine:
// nothing, cut it now, keep it cut, or start it again.
inline int stallStep(StallState& s, float engineHealth, float dt, float roll, float length) {
    dt = frame(dt);
    if (dt <= 0.f) return s.off > 0.f ? kStallHold : kStallNone;
    if (s.off > 0.f) {
        s.off -= dt;
        if (s.off > 0.f) return kStallHold;
        s.off = 0.f;
        s.rest = kStallRest;
        return kStallRestart;
    }
    if (s.rest > 0.f) {
        s.rest = s.rest > dt ? s.rest - dt : 0.f;
        return kStallNone;
    }
    const float chance = stallChance(engineHealth) * dt;
    if (chance <= 0.f || !(unit(roll) < chance)) return kStallNone;
    s.off = kStallMinSecs + (kStallMaxSecs - kStallMinSecs) * unit(length);
    return kStallCut;
}
// The steering bias of a damaged body: 0 above kPullBelow, up to kPullMost to the side the damage chose (+1 or -1).
inline float steerPull(float bodyHealth, int side) {
    if (!ok(bodyHealth) || bodyHealth >= kPullBelow || side == 0) return 0.f;
    const float f = kPullMost * unit((kPullBelow - bodyHealth) / kPullBelow);
    return side > 0 ? f : -f;
}

}  // namespace ggfeel
