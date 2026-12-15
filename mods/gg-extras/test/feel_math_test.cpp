// Tests of gg_feel_math.h (the aim assist, recoil and Realism arithmetic). No game, no Windows: `test/run.sh` builds
// and runs it with the host compiler and with MinGW under Wine; `build.bat test` does with MSVC.
#include "../gg_feel_math.h"

#include <cstdio>
#include <initializer_list>
#include <limits>

using namespace ggfeel;

static int g_fails = 0, g_checks = 0;
static void ck(bool pass, const char* what) {
    ++g_checks;
    if (!pass) ++g_fails;
    std::printf("%s  %s\n", pass ? "ok  " : "FAIL", what);
}
static bool near(float a, float b, float eps = 1e-4f) { return std::fabs(a - b) <= eps; }
static const float kNan = std::numeric_limits<float>::quiet_NaN();
static const float kInf = std::numeric_limits<float>::infinity();

// A point `dist` ahead of a camera at the origin looking along +y, `yaw` to the left and `pitch` up of the crosshair.
static V3 at(float dist, float yawDeg, float pitchDeg) {
    const V3 d = dirOf(Angles{yawDeg * kRad, pitchDeg * kRad});
    return V3{d.x * dist, d.y * dist, d.z * dist};
}
static const V3 kCam{0.f, 0.f, 0.f};
static const Angles kAhead{0.f, 0.f};

static void basics() {
    ck(near(std::fabs(wrapPi(3.f * kPi)), kPi) && near(std::fabs(wrapPi(-3.f * kPi)), kPi) && wrapPi(-3.f * kPi) > -kPi - 1e-6f && near(wrapPi(0.5f), 0.5f), "angles wrap into (-pi, pi]");
    ck(wrapPi(kNan) == 0.f && wrapPi(kInf) == 0.f, "a bad angle wraps to 0");
    ck(frame(0.016f) == 0.016f && frame(5.f) == 0.1f && frame(-1.f) == 0.f && frame(kNan) == 0.f, "a frame is 0 to 0.1 s");
    ck(approach(0.f, 5.f) == 0.f && approach(0.016f, 0.f) == 0.f && approach(0.016f, kNan) == 0.f, "no time or no rate closes nothing");
    ck(approach(0.016f, 5.f) > 0.f && approach(10.f, 1000.f) < 1.f + 1e-6f && approach(0.05f, 5.f) > approach(0.01f, 5.f),
       "approach grows with time and stays under 1");
    const Angles a = anglesOf(dirOf(Angles{0.7f, -0.3f}));
    ck(near(a.yaw, 0.7f) && near(a.pitch, -0.3f), "a direction gives its angles back");
    const V3 left = dirOf(Angles{90.f * kRad, 0.f});
    ck(near(left.x, -1.f) && near(left.y, 0.f), "yaw grows to the left (-x when looking along +y)");
}

static void cone() {
    const AimOffset o = aimOffset(kCam, kAhead, at(20.f, 3.f, -2.f));
    ck(o.valid && near(o.yaw, 3.f * kRad) && near(o.pitch, -2.f * kRad) && near(o.dist, 20.f, 1e-3f), "the offset to a point is its yaw and pitch");
    ck(o.angle > 3.f * kRad && o.angle < 3.7f * kRad, "the angle to a point is the angle between the two directions");
    ck(inCone(o, 4.f * kRad) && !inCone(o, 3.f * kRad), "inside the cone, outside a smaller one");
    ck(!aimOffset(kCam, kAhead, at(1.f, 0.f, 0.f)).valid, "a point closer than 1.5 m is not assisted");
    ck(!aimOffset(kCam, kAhead, at(81.f, 0.f, 0.f)).valid && aimOffset(kCam, kAhead, at(79.f, 0.f, 0.f)).valid, "nor one beyond 80 m");
    ck(!aimOffset(kCam, kAhead, V3{kNan, 1.f, 1.f}).valid && !aimOffset(V3{kInf, 0.f, 0.f}, kAhead, at(20.f, 0.f, 0.f)).valid &&
           !aimOffset(kCam, Angles{kNan, 0.f}, at(20.f, 0.f, 0.f)).valid,
       "a position or a view that is not a number gives no offset");
    ck(!inCone(AimOffset{}, 1.f) && !inCone(o, 0.f) && !inCone(o, kNan), "no cone for an invalid offset or a bad cone");
    const AimOffset behind = aimOffset(kCam, kAhead, at(20.f, 180.f, 0.f));
    ck(behind.valid && !inCone(behind, 15.f * kRad), "a target behind the player is outside any cone offered");
    const AimOffset wrap = aimOffset(kCam, Angles{179.f * kRad, 0.f}, at(20.f, -179.f, 0.f));
    ck(wrap.valid && near(wrap.yaw, 2.f * kRad, 1e-3f), "the offset takes the short way round across +-180 degrees");
    const AimOffset moved = aimOffset(V3{100.f, -50.f, 12.f}, Angles{0.4f, 0.1f}, V3{100.f + dirOf(Angles{0.45f, 0.1f}).x * 30.f, -50.f + dirOf(Angles{0.45f, 0.1f}).y * 30.f, 12.f + dirOf(Angles{0.45f, 0.1f}).z * 30.f});
    ck(moved.valid && near(moved.yaw, 0.05f, 1e-3f) && near(moved.pitch, 0.f, 1e-3f), "the offset is relative to where the camera is and looks");
}

static void closeness() {
    const float c = 6.f * kRad;
    ck(aimCloseness(aimOffset(kCam, kAhead, at(20.f, 0.f, 0.f)), c) == 1.f, "closeness is 1 on the target");
    ck(aimCloseness(aimOffset(kCam, kAhead, at(20.f, 0.5f, 0.f)), c) == 1.f, "and anywhere on its body");
    const float mid = aimCloseness(aimOffset(kCam, kAhead, at(20.f, 3.f, 0.f)), c);
    const float edge = aimCloseness(aimOffset(kCam, kAhead, at(20.f, 5.9f, 0.f)), c);
    ck(mid > 0.f && mid < 1.f && edge < mid && edge < 0.01f, "it falls smoothly to 0 at the cone's edge");
    ck(aimCloseness(aimOffset(kCam, kAhead, at(20.f, 6.5f, 0.f)), c) == 0.f, "and is 0 outside");
    float last = 1.f;
    bool falls = true;
    for (float d = 0.f; d <= 6.f; d += 0.1f) {
        const float v = aimCloseness(aimOffset(kCam, kAhead, at(30.f, d, 0.f)), c);
        if (v > last + 1e-6f) falls = false;
        last = v;
    }
    ck(falls, "closeness never rises on the way out");
    ck(aimLookScale(1.f, 1.f) == 1.f - kAimMaxSlow && aimLookScale(0.f, 1.f) == 1.f && aimLookScale(1.f, 0.f) == 1.f, "the look slows only with strength and closeness");
    ck(aimLookScale(9.f, 9.f) == 1.f - kAimMaxSlow && aimLookScale(kNan, 1.f) == 1.f && aimLookScale(1.f, kNan) == 1.f && aimLookScale(-3.f, 1.f) == 1.f,
       "the look never slows below 55 % and bad input leaves it alone");
    ck(aimLookScale(0.5f, 1.f) > aimLookScale(1.f, 1.f) && aimLookScale(0.5f, 1.f) < 1.f, "half the strength slows half as much");
}

static void choice() {
    const float c = 6.f * kRad;
    AimCandidate two[2];
    two[0].pos = at(20.f, 4.f, 0.f);
    two[0].valid = true;
    two[1].pos = at(20.f, 1.f, 0.f);
    two[1].valid = true;
    ck(aimChoose(kCam, kAhead, two, 2, c, -1) == 1, "the target nearest the crosshair is chosen");
    two[1].valid = false;
    ck(aimChoose(kCam, kAhead, two, 2, c, -1) == 0, "a candidate ruled out (dead, friendly, no line of sight) is skipped");
    two[0].valid = false;
    ck(aimChoose(kCam, kAhead, two, 2, c, -1) == -1, "no valid candidate, no target");
    two[0].valid = two[1].valid = true;
    two[0].pos = at(20.f, 8.f, 0.f);
    two[1].pos = at(20.f, -9.f, 0.f);
    ck(aimChoose(kCam, kAhead, two, 2, c, 0) == -1, "nobody inside the cone, no target, even with one held");
    two[0].pos = at(20.f, 2.0f, 0.f);
    two[1].pos = at(20.f, 1.8f, 0.f);
    ck(aimChoose(kCam, kAhead, two, 2, c, 0) == 0, "the held target is kept against one only slightly better");
    ck(aimChoose(kCam, kAhead, two, 2, c, -1) == 1, "without a held target the slightly better one wins");
    two[1].pos = at(20.f, 0.5f, 0.f);
    ck(aimChoose(kCam, kAhead, two, 2, c, 0) == 1, "a clearly better target takes over");
    two[0].pos = at(60.f, 2.f, 0.f);
    two[1].pos = at(10.f, 2.f, 0.f);
    ck(aimChoose(kCam, kAhead, two, 2, c, -1) == 1, "equally near the crosshair, the closer target wins");
    ck(aimChoose(kCam, kAhead, nullptr, 5, c, -1) == -1 && aimChoose(kCam, kAhead, two, 0, c, 1) == -1, "no list, no target");
    ck(aimChoose(kCam, kAhead, two, 2, c, 7) == 1, "a held index that is not in the list is ignored");
    two[0].pos = V3{kNan, kNan, kNan};
    ck(aimChoose(kCam, kAhead, two, 2, c, 0) == 1, "a candidate whose position is not a number is skipped");
}

static void pull() {
    const float c = 6.f * kRad, dt = 1.f / 60.f;
    const AimOffset o = aimOffset(kCam, kAhead, at(20.f, 3.f, 1.f));
    const Turn t = aimPull(o, kAhead, c, 1.f, 1.f, dt);
    ck(t.yaw > 0.f && t.pitch > 0.f, "the pull goes towards the target");
    ck(near(t.yaw / t.pitch, 3.f, 0.05f), "along the line from the crosshair to it");
    const float size = std::sqrt(t.yaw * t.yaw + t.pitch * t.pitch);
    ck(size <= kAimPullSpeed * dt + 1e-7f, "never faster than the speed limit");
    ck(size < o.angle * 0.1f, "one frame closes only a small share of the gap (no snap)");
    const Turn half = aimPull(o, kAhead, c, 0.5f, 1.f, dt);
    ck(std::fabs(half.yaw) < std::fabs(t.yaw) && half.yaw > 0.f, "less strength pulls less");
    const Turn none = aimPull(o, kAhead, c, 0.f, 1.f, dt);
    ck(none.yaw == 0.f && none.pitch == 0.f, "no strength, no pull");
    const Turn cold = aimPull(o, kAhead, c, 1.f, 0.f, dt);
    ck(cold.yaw == 0.f && cold.pitch == 0.f, "a target just taken is not pulled to yet");
    const Turn warm = aimPull(o, kAhead, c, 1.f, 0.5f, dt);
    ck(warm.yaw > 0.f && warm.yaw < t.yaw, "the pull fades in");
    const Turn out = aimPull(aimOffset(kCam, kAhead, at(20.f, 7.f, 0.f)), kAhead, c, 1.f, 1.f, dt);
    ck(out.yaw == 0.f && out.pitch == 0.f, "nothing outside the cone");
    const Turn on = aimPull(aimOffset(kCam, kAhead, at(20.f, 0.3f, 0.f)), kAhead, c, 1.f, 1.f, dt);
    ck(on.yaw == 0.f && on.pitch == 0.f, "nothing once the crosshair is on the body");
    const Turn bad = aimPull(o, kAhead, c, kNan, 1.f, dt);
    const Turn bad2 = aimPull(o, kAhead, c, 1.f, 1.f, kNan);
    const Turn bad3 = aimPull(AimOffset{}, kAhead, c, 1.f, 1.f, dt);
    ck(bad.yaw == 0.f && bad2.yaw == 0.f && bad3.yaw == 0.f && bad3.pitch == 0.f, "bad input pulls nothing");
    const Turn hitch = aimPull(o, kAhead, c, 1.f, 1.f, 3.f);
    ck(std::sqrt(hitch.yaw * hitch.yaw + hitch.pitch * hitch.pitch) <= kAimPullSpeed * 0.1f + 1e-6f, "a hitch of seconds still turns under 1.5 degrees");
    const Turn left = aimPull(aimOffset(kCam, kAhead, at(20.f, -3.f, -1.f)), kAhead, c, 1.f, 1.f, dt);
    ck(left.yaw < 0.f && left.pitch < 0.f, "a target right and below pulls right and down");

    // Followed frame by frame the crosshair settles on the body's edge and never passes it.
    Angles look = kAhead;
    const V3 target = at(25.f, 4.f, -2.f);
    float ramp = 0.f, worst = 0.f, before = aimOffset(kCam, look, target).angle;
    bool closer = true;
    for (int i = 0; i < 600; ++i) {
        ramp = aimRamp(ramp, dt);
        const AimOffset now = aimOffset(kCam, look, target);
        const Turn s = aimPull(now, look, c, 1.f, ramp, dt);
        const float step = std::sqrt(s.yaw * s.yaw + s.pitch * s.pitch);
        if (step > worst) worst = step;
        look.yaw += s.yaw;
        look.pitch += s.pitch;
        const float after = aimOffset(kCam, look, target).angle;
        if (after > before + 1e-6f) closer = false;
        before = after;
    }
    const AimOffset end = aimOffset(kCam, look, target);
    ck(closer, "every frame of the pull brings the crosshair closer");
    ck(end.angle <= aimBody(end.dist) + 0.05f * kRad && end.angle >= aimBody(end.dist) - 0.02f * kRad, "it settles at the edge of the body, not past it");
    ck(worst <= kAimPullSpeed * dt + 1e-7f && worst < 0.25f * kRad, "and no frame of it turns more than a quarter degree at 60 fps");
    ck(aimRamp(0.f, 0.15f) > 0.3f && aimRamp(0.9f, 1.f) == 1.f && aimRamp(kNan, 0.01f) > 0.f && aimRamp(0.5f, kNan) == 0.5f, "the fade-in runs 0 to 1 in 0.3 s");

    // Looking steeply up, the yaw step is larger (yaw covers less there) but the turn on screen is still limited.
    const Angles up{0.f, 60.f * kRad};
    const AimOffset steep = aimOffset(kCam, up, at(20.f, 4.f, 60.f));
    const Turn st = aimPull(steep, up, c, 1.f, 1.f, dt);
    ck(steep.valid && st.yaw > 0.f && st.yaw * std::cos(up.pitch) <= kAimPullSpeed * dt + 1e-7f, "the limit holds when looking steeply up");
}

static void recoil() {
    ck(recoilProfile(kNoRecoil).kick == 0.f && recoilProfile(-4).kick == 0.f && recoilProfile(99).kick == 0.f, "no class, no recoil");
    bool all = true;
    for (int c = kPistol; c < kWeaponClassCount; ++c) {
        const RecoilProfile p = recoilProfile(c);
        if (!(p.kick > 0.f && p.kick <= 2.f * kRad && p.drift > 0.f && p.drift < p.kick && p.gap > 0.f && p.recover > 0.f && p.recover < 1.f)) all = false;
    }
    ck(all, "every gun class kicks up to 2 degrees, drifts less than it kicks, and comes back in part");
    ck(recoilProfile(kShotgun).kick > recoilProfile(kPistol).kick && recoilProfile(kPistol).kick > recoilProfile(kSmg).kick &&
           recoilProfile(kSniper).kick > recoilProfile(kRifle).kick && recoilProfile(kRevolver).kick > recoilProfile(kPistol).kick,
       "heavier guns kick harder per shot");

    ck(recoilStance(0.f, false, false) == 1.f, "standing still, hip fire: the plain kick");
    ck(near(recoilStance(6.f, false, false), 1.5f) && near(recoilStance(60.f, false, false), 1.5f) && recoilStance(3.f, false, false) > 1.f, "stronger when moving, up to +50 %");
    ck(recoilStance(0.f, true, false) < 1.f && recoilStance(0.f, false, true) < 1.f && recoilStance(0.f, true, true) < recoilStance(0.f, true, false), "weaker crouched, weaker aiming, weakest both");
    ck(recoilStance(kNan, false, false) == 1.f && recoilStance(-5.f, false, false) == 1.f, "a bad speed counts as standing");

    RecoilState s;
    ck(recoilIdle(s), "a new state is idle");
    Turn t = recoilStep(s, 1.f / 60.f);
    ck(t.yaw == 0.f && t.pitch == 0.f && recoilIdle(s), "no shot, no turn");
    ck(recoilShot(s, kPistol, 1.f, 1.f, 0.5f) && !recoilIdle(s), "a shot loads the kick");
    ck(!recoilShot(s, kPistol, 1.f, 1.f, 0.5f), "the same shot still reported is not a second one");
    float up = 0.f, side = 0.f, peak = 0.f, biggest = 0.f;
    for (int i = 0; i < 240; ++i) {
        t = recoilStep(s, 1.f / 60.f);
        up += t.pitch;
        side += t.yaw;
        if (up > peak) peak = up;
        if (std::fabs(t.pitch) > biggest) biggest = std::fabs(t.pitch);
    }
    const RecoilProfile p = recoilProfile(kPistol);
    ck(peak > p.kick * 0.8f && peak <= p.kick + 1e-6f, "the view kicks up by the class's kick");
    ck(biggest < p.kick * 0.5f, "over several frames, not in one");
    ck(near(up, p.kick * (1.f - p.recover), 1e-4f), "then comes back by the recover share and keeps the rest");
    ck(side > 0.f && near(side, p.drift * 0.5f * (1.f - p.recover * 0.5f), 1e-4f), "the drift goes the way the number says");
    ck(recoilIdle(s), "and the state is idle again");

    RecoilState l;
    recoilShot(l, kPistol, 1.f, 1.f, -1.f);
    float lside = 0.f;
    for (int i = 0; i < 240; ++i) lside += recoilStep(l, 1.f / 60.f).yaw;
    ck(lside < 0.f, "a negative number drifts the other way");

    RecoilState a, b;
    recoilShot(a, kRifle, 1.f, recoilStance(6.f, false, false), 0.f);
    recoilShot(b, kRifle, 1.f, recoilStance(0.f, true, true), 0.f);
    ck(a.pendingPitch > b.pendingPitch * 2.f, "running kicks over twice as hard as crouched and aiming");
    RecoilState z;
    ck(!recoilShot(z, kRifle, 0.f, 1.f, 0.f) && recoilIdle(z), "the slider at 0 is no recoil");
    ck(!recoilShot(z, kNoRecoil, 1.f, 1.f, 0.f) && recoilIdle(z), "a weapon that does not recoil adds nothing");
    ck(!recoilShot(z, kRifle, kNan, 1.f, 0.f) && !recoilShot(z, kRifle, 1.f, kInf, 0.f) && !recoilShot(z, kRifle, 1.f, 1.f, kNan) && recoilIdle(z), "bad input adds nothing");
    RecoilState d1, d2;
    recoilShot(d1, kRifle, 1.f, 1.f, 0.f);
    recoilShot(d2, kRifle, 2.f, 1.f, 0.f);
    ck(near(d2.pendingPitch, d1.pendingPitch * 2.f, 1e-6f), "the slider at 2 doubles it");
    RecoilState d3;
    recoilShot(d3, kRifle, 50.f, 1.f, 0.f);
    ck(near(d3.pendingPitch, d2.pendingPitch, 1e-6f), "and more than 2 is 2");

    // Automatic fire: the view climbs while shooting, never by a jump, and settles when it stops.
    RecoilState m;
    Rng rng;
    float climb = 0.f, jump = 0.f, drift = 0.f, most = 0.f;
    int shots = 0;
    for (int i = 0; i < 120; ++i) {  // two seconds of holding the trigger; the game reports a shot every frame
        if (recoilShot(m, kMg, 1.f, 1.f, rng.signedUnit())) ++shots;
        t = recoilStep(m, 1.f / 60.f);
        climb += t.pitch;
        drift += t.yaw;
        if (std::fabs(t.pitch) > jump) jump = std::fabs(t.pitch);
        if (std::fabs(t.yaw) > jump) jump = std::fabs(t.yaw);
        if (m.pendingPitch > most) most = m.pendingPitch;
    }
    ck(shots >= 30 && shots <= 40, "shots closer together than the class's gap count once (about 20 a second here)");
    ck(climb > 5.f * kRad, "sustained fire climbs");
    ck(jump < 0.5f * kRad, "with no frame turning more than half a degree");
    ck(most <= kRecoilMostPending && std::fabs(drift) < climb, "what is pending stays bounded and the drift stays smaller than the climb");
    const float held = climb;
    for (int i = 0; i < 600 && !recoilIdle(m); ++i) climb += recoilStep(m, 1.f / 60.f).pitch;
    ck(recoilIdle(m) && climb < held && climb > 0.f, "after the burst the view comes part of the way back and rests");

    RecoilState h;
    recoilShot(h, kShotgun, 2.f, 1.5f, 1.f);
    t = recoilStep(h, 30.f);
    ck(std::fabs(t.pitch) <= kRecoilMostPending && std::fabs(t.yaw) <= kRecoilMostPending, "a hitch cannot turn more than what was pending");
    RecoilState n;
    recoilShot(n, kPistol, 1.f, 1.f, 0.f);
    const RecoilState keep = n;
    t = recoilStep(n, kNan);
    const Turn t0 = recoilStep(n, 0.f);
    ck(t.pitch == 0.f && t0.pitch == 0.f && n.pendingPitch == keep.pendingPitch, "a frame of no length does nothing");

    Rng r1, r2;
    bool same = true, inRange = true;
    float sum = 0.f;
    for (int i = 0; i < 2000; ++i) {
        const float v = r1.signedUnit();
        if (v != r2.signedUnit()) same = false;
        if (v < -1.f || v >= 1.f) inRange = false;
        sum += v;
    }
    ck(same && inRange, "the drift numbers repeat exactly and stay in -1 to 1");
    ck(std::fabs(sum / 2000.f) < 0.1f, "and lean neither way");
    Rng zero;
    zero.s = 0;
    ck(zero.next() != 0 && zero.unit01() >= 0.f && zero.unit01() < 1.f, "a zero seed still gives numbers");
}

static void sway() {
    SwayState s;
    Turn t = swayStep(s, 1.f / 60.f, false, 0.f, false);
    ck(t.yaw == 0.f && t.pitch == 0.f && swayIdle(s), "off and at rest: nothing");
    float most = 0.f, far = 0.f, sumY = 0.f, sumP = 0.f;
    for (int i = 0; i < 1200; ++i) {
        t = swayStep(s, 1.f / 60.f, true, 6.f, false);
        sumY += t.yaw;
        sumP += t.pitch;
        const float step = std::fabs(t.yaw) > std::fabs(t.pitch) ? std::fabs(t.yaw) : std::fabs(t.pitch);
        if (step > most) most = step;
        const float off = std::fabs(s.yaw) > std::fabs(s.pitch) ? std::fabs(s.yaw) : std::fabs(s.pitch);
        if (off > far) far = off;
    }
    ck(far > 0.2f * kRad && far <= kSwayStill + kSwayMoving + 1e-6f, "moving, the view sways within half a degree");
    ck(most <= kSwayMostStep / 60.f + 1e-7f, "slowly");
    ck(near(sumY, s.yaw, 1e-4f) && near(sumP, s.pitch, 1e-4f), "the turns given add up to the offset it holds (no drift)");
    for (int i = 0; i < 600 && !swayIdle(s); ++i) {
        t = swayStep(s, 1.f / 60.f, false, 6.f, false);
        sumY += t.yaw;
        sumP += t.pitch;
    }
    ck(swayIdle(s) && near(sumY, 0.f, 1e-4f) && near(sumP, 0.f, 1e-4f), "switched off, the view comes back to where the player aims");
    SwayState still, crouch, run;
    float fs = 0.f, fc = 0.f, fr = 0.f;
    for (int i = 0; i < 1200; ++i) {
        swayStep(still, 1.f / 60.f, true, 0.f, false);
        swayStep(crouch, 1.f / 60.f, true, 0.f, true);
        swayStep(run, 1.f / 60.f, true, 6.f, false);
        if (std::fabs(still.yaw) > fs) fs = std::fabs(still.yaw);
        if (std::fabs(crouch.yaw) > fc) fc = std::fabs(crouch.yaw);
        if (std::fabs(run.yaw) > fr) fr = std::fabs(run.yaw);
    }
    ck(fc < fs && fs < fr && fs < 0.06f * kRad, "least crouched, little standing, most moving");
    SwayState b;
    t = swayStep(b, kNan, true, 6.f, false);
    const Turn t2 = swayStep(b, 1.f / 60.f, true, kNan, false);
    ck(t.yaw == 0.f && t.pitch == 0.f && ok(t2.yaw) && ok(t2.pitch) && ok(b.yaw), "bad input never gives a bad turn");
}

static void falls() {
    FallState s;
    ck(fallStep(s, false, 10.f) == 0.f && !s.falling, "standing: no fall");
    ck(fallStep(s, true, 10.f) == 0.f && fallStep(s, true, 12.f) == 0.f && fallStep(s, true, 6.f) == 0.f && s.falling, "in the air: counting");
    ck(near(fallStep(s, false, 2.f), 10.f) && !s.falling, "landing gives the drop from the highest point");
    ck(fallStep(s, false, 2.f) == 0.f, "once");
    fallStep(s, true, 5.f);
    ck(fallStep(s, false, 8.f) == 0.f, "landing higher than the start (a jump onto a ledge) is no drop");
    fallStep(s, true, 50.f);
    fallReset(s);
    ck(fallStep(s, false, 0.f) == 0.f, "a fall called off (a teleport, a vehicle) costs nothing");
    fallStep(s, true, 50.f);
    ck(fallStep(s, true, kNan) == 0.f && fallStep(s, false, 0.f) == 0.f, "a height that is not a number calls the fall off");

    ck(fallDamage(0.f) == 0.f && fallDamage(3.5f) == 0.f && fallDamage(-4.f) == 0.f && fallDamage(kNan) == 0.f, "a short drop costs nothing extra");
    ck(fallDamage(14.f) == 1.f && fallDamage(500.f) == 1.f && fallDamage(kInf) == 0.f, "14 m or more costs everything");
    ck(near(fallDamage(8.75f), 0.5f) && fallDamage(6.f) < fallDamage(10.f), "in between it grows with the height");
    ck(fallHealth(200, 200, 2.f) == 200 && fallHealth(200, 200, 8.75f) == 100 && fallHealth(200, 200, 30.f) == 0, "health after a drop");
    ck(fallHealth(40, 200, 8.75f) == 0 && fallHealth(0, 200, 30.f) == 0 && fallHealth(-5, 200, 30.f) == -5 && fallHealth(150, 0, 30.f) == 150, "never below 0, and odd health numbers are left alone");
}

static void vehicles() {
    ck(stallChance(1000.f) == 0.f && stallChance(400.f) == 0.f && stallChance(kNan) == 0.f, "a sound engine never cuts out");
    ck(near(stallChance(100.f), kStallPerSec) && near(stallChance(-200.f), kStallPerSec) && stallChance(300.f) > 0.f && stallChance(300.f) < stallChance(150.f), "a worse engine cuts out more often");

    StallState s;
    ck(stallStep(s, 1000.f, 0.016f, 0.f, 0.5f) == kStallNone, "sound engine, lowest roll: nothing");
    ck(stallStep(s, 100.f, 0.016f, 0.9f, 0.5f) == kStallNone, "bad engine, high roll: nothing this frame");
    ck(stallStep(s, 100.f, 0.016f, 0.f, 0.f) == kStallCut && near(s.off, kStallMinSecs), "bad engine, low roll: it cuts out, for the shortest time with length 0");
    int holds = 0, ev = kStallHold;
    for (int i = 0; i < 1000 && ev == kStallHold; ++i) {
        ev = stallStep(s, 100.f, 0.016f, 0.f, 0.f);
        if (ev == kStallHold) ++holds;
    }
    ck(ev == kStallRestart && holds >= 45 && holds <= 52, "it stays cut for that long, then starts again");
    int quiet = 0;
    for (int i = 0; i < 1000 && stallStep(s, 100.f, 0.016f, 0.f, 0.f) == kStallNone; ++i) ++quiet;
    ck(quiet >= 185 && quiet <= 190, "and runs at least three seconds before it may cut out again");
    StallState l;
    stallStep(l, 100.f, 0.016f, 0.f, 1.f);
    ck(near(l.off, kStallMaxSecs), "length 1 is the longest cut");
    StallState b;
    ck(stallStep(b, 100.f, kNan, 0.f, 0.f) == kStallNone && stallStep(b, 100.f, 0.016f, kNan, 0.f) == kStallCut, "no frame, no event; a bad roll counts as the lowest");
    StallState held;
    held.off = 1.f;
    ck(stallStep(held, 100.f, 0.f, 0.f, 0.f) == kStallHold && held.off == 1.f, "a frame of no length keeps a cut engine cut");
    // Over ten minutes with an engine at 250 the share of time cut stays small: the car is still drivable.
    StallState d;
    Rng rng;
    int cutFrames = 0, cuts = 0;
    for (int i = 0; i < 36000; ++i) {
        const int e = stallStep(d, 250.f, 1.f / 60.f, rng.unit01(), rng.unit01());
        if (e == kStallCut) ++cuts;
        if (e == kStallCut || e == kStallHold) ++cutFrames;
    }
    ck(cuts > 10 && cuts < 110 && cutFrames < 36000 / 4, "a half-wrecked engine cuts out now and then, under a quarter of the time");

    ck(steerPull(1000.f, 1) == 0.f && steerPull(700.f, 1) == 0.f && steerPull(300.f, 0) == 0.f && steerPull(kNan, 1) == 0.f, "a sound body steers straight");
    ck(steerPull(350.f, 1) > 0.f && near(steerPull(350.f, -1), -steerPull(350.f, 1)) && steerPull(100.f, 1) > steerPull(350.f, 1), "a damaged one pulls to its side, more when worse");
    ck(near(steerPull(0.f, 1), kPullMost) && near(steerPull(-900.f, -1), -kPullMost), "never more than the limit");
}

// The 1.4.0 sliders: what each one asks of the assist stays inside its limits and larp's, and more on a slider never
// does less.
static void tuning() {
    const AimTune d = aimTune(0.5f, 0.5f, 6.f, 80.f);
    const AimTune def;
    ck(d.slow == def.slow && d.pull == def.pull && near(d.cone, def.cone) && d.reach == def.reach && def.slow == 0.5f &&
           def.pull == 0.5f && near(def.cone, 6.f * kRad) && def.reach == kAimFar,
       "the sliders' defaults are 1.3.0's: strength 0.5 for both, 6 degrees, 80 m");
    const AimTune lo = aimTune(-5.f, 0.f, 0.f, 0.f), hi = aimTune(9.f, 7.f, 90.f, 500.f);
    ck(lo.slow == kTuneStrengthMin && lo.pull == kTuneStrengthMin && near(lo.cone, kTuneConeMin * kRad) && lo.reach == kTuneReachMin,
       "a value below a slider's range is its lowest");
    ck(hi.slow == kTuneStrengthMax && hi.pull == kTuneStrengthMax && near(hi.cone, kTuneConeMax * kRad) && hi.reach == kAimFar,
       "a value above it is its highest, and the range never goes past 80 m");
    const AimTune bad = aimTune(kNan, kInf, kNan, -kInf);
    ck(bad.slow == def.slow && bad.pull == def.pull && near(bad.cone, def.cone) && bad.reach == kTuneReachDefault,
       "a value that is not a number (or infinite) is the slider's default");

    // Every slider value, and a sweep of frames from 240 fps to a hitch: inside the caps.
    bool slowCapped = true, turnCapped = true, slowMono = true, pullMono = true, speedMono = true;
    float lastScale = 2.f, lastStep = -1.f, lastSpeed = -1.f;
    const AimOffset o = aimOffset(kCam, kAhead, at(20.f, 3.f, 1.f));
    for (int i = 0; i <= 40; ++i) {
        const float s = -0.5f + 0.05f * float(i);  // -0.5 to 1.5: past both ends of the slider
        const AimTune t = aimTune(s, s, 12.f, 80.f);
        for (float nearness : {0.f, 0.3f, 1.f}) {
            const float scale = aimLookScale(t.slow, nearness);
            if (!(scale >= 1.f - kAimMaxSlow - 1e-6f && scale >= kLookAssistMinScale && scale <= 1.f)) slowCapped = false;
        }
        const float slowest = aimTuneSlowest(t);
        if (slowest > lastScale + 1e-6f) slowMono = false;
        lastScale = slowest;
        for (float dt : {1.f / 240.f, 1.f / 60.f, 1.f / 30.f, 0.1f, 5.f}) {
            for (float yaw : {0.5f, 3.f, 11.f}) {
                const Turn tt = aimPull(aimOffset(kCam, kAhead, at(20.f, yaw, 1.f)), kAhead, t.cone, t.pull, 1.f, dt);
                if (!(std::fabs(tt.yaw) <= kLookAssistMaxTurn && std::fabs(tt.pitch) <= kLookAssistMaxTurn)) turnCapped = false;
            }
        }
        const Turn step = aimPull(o, kAhead, t.cone, t.pull, 1.f, 1.f / 60.f);
        const float size = std::sqrt(step.yaw * step.yaw + step.pitch * step.pitch);
        if (size < lastStep - 1e-9f) pullMono = false;
        lastStep = size;
        const float speed = aimTunePullSpeed(t);
        if (speed < lastSpeed || speed > kAimPullSpeed + 1e-7f) speedMono = false;
        lastSpeed = speed;
    }
    ck(slowCapped, "no slowdown value makes the look slower than 55 % (look_assist would take 25 %)");
    ck(turnCapped, "no pull value turns more than 0.03 radians in a frame, even in a hitch");
    ck(slowMono && aimTuneSlowest(aimTune(1.f, 0.5f, 6.f, 80.f)) < aimTuneSlowest(aimTune(0.1f, 0.5f, 6.f, 80.f)),
       "more slowdown strength slows the look more, never less");
    ck(pullMono && speedMono && aimTunePullSpeed(aimTune(0.5f, 1.f, 6.f, 80.f)) > aimTunePullSpeed(aimTune(0.5f, 0.1f, 6.f, 80.f)),
       "more pull strength pulls harder and faster, never less");
    ck(near(aimTuneSlowest(aimTune(1.f, 1.f, 6.f, 80.f)), 1.f - kAimMaxSlow) && near(aimTunePullSpeed(aimTune(1.f, 1.f, 6.f, 80.f)), kAimPullSpeed),
       "at full strength: 55 % look speed and 14 degrees a second, as 1.3.0's strength slider at 1");
    ck(aimTune(0.9f, 0.2f, 6.f, 80.f).slow == 0.9f && aimTune(0.9f, 0.2f, 6.f, 80.f).pull == 0.2f, "the two strengths are set apart");

    // The cone and the range: a wider cone or a longer range takes in more, never less.
    bool coneMono = true, reachMono = true;
    bool prevIn = false, prevFar = false;
    const AimOffset side = aimOffset(kCam, kAhead, at(20.f, 7.f, 0.f));
    const AimOffset far50 = aimOffset(kCam, kAhead, at(50.f, 1.f, 0.f));
    for (int i = 0; i <= 24; ++i) {
        const float x = float(i) * 0.5f + 1.f;  // 1 to 13 degrees
        const bool in = aimInReach(side, aimTune(0.5f, 0.5f, x, 80.f));
        if (prevIn && !in) coneMono = false;
        prevIn = in;
        const bool reach = aimInReach(far50, aimTune(0.5f, 0.5f, 6.f, float(i) * 4.f));  // 0 to 96 m
        if (prevFar && !reach) reachMono = false;
        prevFar = reach;
    }
    ck(coneMono && !aimInReach(side, aimTune(0.5f, 0.5f, 6.f, 80.f)) && aimInReach(side, aimTune(0.5f, 0.5f, 8.f, 80.f)),
       "a target 7 degrees off is out of a 6-degree cone and in an 8-degree one, and widening never drops it");
    ck(reachMono && !aimInReach(far50, aimTune(0.5f, 0.5f, 6.f, 40.f)) && aimInReach(far50, aimTune(0.5f, 0.5f, 6.f, 60.f)),
       "a target 50 m away is out of a 40 m range and in a 60 m one, and lengthening never drops it");
    AimCandidate two[2];
    two[0].pos = at(50.f, 0.5f, 0.f);
    two[0].valid = true;
    two[1].pos = at(15.f, 3.f, 0.f);
    two[1].valid = true;
    ck(aimChoose(kCam, kAhead, two, 2, 6.f * kRad, -1) == 0 && aimChoose(kCam, kAhead, two, 2, 6.f * kRad, -1, 30.f) == 1 &&
           aimChoose(kCam, kAhead, two, 2, 6.f * kRad, 0, 30.f) == 1 && aimChoose(kCam, kAhead, two, 1, 6.f * kRad, -1, 30.f) == -1,
       "the target choice skips whoever is beyond the range, a held target included");
    ck(aimChoose(kCam, kAhead, two, 2, 6.f * kRad, -1, kNan) == -1, "a range that is not a number takes in nobody");
}

int main() {
    basics();
    cone();
    closeness();
    choice();
    pull();
    tuning();
    recoil();
    sway();
    falls();
    vehicles();
    std::printf("%d checks, %d failed\n", g_checks, g_fails);
    return g_fails ? 1 : 0;
}
