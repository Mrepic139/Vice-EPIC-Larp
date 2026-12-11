// GG Extras: "Your phone becomes the map" (included by gg_extras.cpp, inside its namespace).
//
// While the launcher's phone map is on, the script tick writes where you are about five times a second (through the
// shared-files thread: shared_files.inl), and puts a pin on the game's map where you tapped the phone. The game has no
// native that sets its own waypoint, so the pin is a blip in the waypoint style (blip_style_waypoint, as Kerosene draws
// its markers): it shows on the map and the radar, but the game's route line does not lead to it. Off, nothing here
// runs.
namespace phone {
constexpr double kEvery = 0.2;
double g_lastState = -1.0;
uint64_t g_seq = 0;
int g_pin = 0;              // the pin's blip (0: none)
double g_pinX = 0, g_pinY = 0;
double g_pinChecked = 0;
bool g_pinThere = false;    // the blip still existed at the last look

void removePin() {
    if (g_pin) n::REMOVE_BLIP(&g_pin);
    g_pin = 0;
    g_pinThere = false;
}

const char* compass(double dx, double dy) {
    static const char* const names[] = {"north", "north-east", "east", "south-east", "south", "south-west", "west",
                                        "north-west"};
    double a = std::atan2(dx, dy) * 180.0 / 3.14159265358979 + 22.5;
    while (a < 0) a += 360.0;
    return names[int(a / 45.0) % 8];
}

void apply(const PhoneCommand& c, const Entity& p) {
    if (c.clear) {
        const bool had = g_pin != 0;
        removePin();
        if (had) notify("GG Extras: the pin from your phone is cleared");
        return;
    }
    const Vec3 here = n::GET_ENTITY_COORDS(p);
    const Vec3 at = vec(float(c.x), float(c.y), finite3(here.x, here.y, here.z) ? here.z : 0.f);
    bool moved = false;
    if (g_pin && n::DOES_BLIP_EXIST(g_pin)) moved = n::SET_BLIP_COORDS(g_pin, at);
    if (!moved) {
        removePin();
        g_pin = n::BLIP_ADD_FOR_COORDS(n::joaat("blip_style_waypoint"), at);
    }
    if (!g_pin) {
        notify("GG Extras: the game didn't take the pin from your phone");
        return;
    }
    g_pinX = c.x;
    g_pinY = c.y;
    g_pinThere = true;
    g_pinChecked = now();
    const double dx = c.x - here.x, dy = c.y - here.y, d = std::sqrt(dx * dx + dy * dy);
    if (d >= 1000.0) notify("GG Extras: pin from your phone, %.1f km %s", d / 1000.0, compass(dx, dy));
    else notify("GG Extras: pin from your phone, %d m %s", int(d), compass(dx, dy));
}

void marker(Text& t, const char* kind, double x, double y) {
    if (!inWorld(x, y)) return;
    t.put("marker ");
    t.put(kind);
    t.ch(' ');
    t.num(x, 1);
    t.ch(' ');
    t.num(y, 1);
    t.ch('\n');
}

void write(const Entity& p) {
    const Entity car = vehicleOf(p);
    const bool inCar = car.valid() && exists(car);
    const Entity e = inCar ? car : p;
    const Vec3 at = n::GET_ENTITY_COORDS(e);
    float h = n::GET_ENTITY_HEADING(e);
    if (!inWorld(at.x, at.y) || !std::isfinite(at.z) || !std::isfinite(h)) return;
    const float speed = n::GET_ENTITY_SPEED(e);
    Text t;
    t.put("larp-phone-map 1\nseq ");
    t.uint(++g_seq);
    t.put("\nplayer ");
    t.num(at.x, 2);
    t.ch(' ');
    t.num(at.y, 2);
    t.ch(' ');
    t.num(std::min(std::max(double(at.z), -1999.0), 9999.0), 2);
    t.ch(' ');
    t.num(std::remainder(double(h), 2.0 * 3.14159265358979), 4);
    t.put("\nvehicle ");
    t.put(inCar ? "1 " : "0 ");
    t.num(std::isfinite(speed) ? std::min(std::max(double(speed), 0.0), 300.0) : 0.0, 1);
    const int hh = n::GET_CLOCK_HOURS(), mm = n::GET_CLOCK_MINUTES();
    if (hh >= 0 && hh < 24 && mm >= 0 && mm < 60) {
        t.put("\nclock ");
        t.uint(uint64_t(hh));
        t.ch(' ');
        t.uint(uint64_t(mm));
    }
    t.ch('\n');
    float wx, wy, wz;
    if (waypoint(&wx, &wy, &wz) && inWorld(wx, wy)) {
        t.put("waypoint ");
        t.num(wx, 1);
        t.ch(' ');
        t.num(wy, 1);
        t.ch('\n');
    }
    if (g_pin && now() - g_pinChecked >= 1.0) {  // the game drops blips on a reload
        g_pinChecked = now();
        g_pinThere = n::DOES_BLIP_EXIST(g_pin);
        if (!g_pinThere) g_pin = 0;
    }
    if (g_pin && g_pinThere) {
        t.put("pin ");
        t.num(g_pinX, 1);
        t.ch(' ');
        t.num(g_pinY, 1);
        t.ch('\n');
    }
    if (!inCar) {
        const Entity last = n::GET_PLAYERS_LAST_VEHICLE();
        if (usable(last)) {
            const Vec3 v = n::GET_ENTITY_COORDS(last);
            marker(t, "car", v.x, v.y);
        }
    }
    if (g_haveDeath) marker(t, "death", g_deathSpot.x, g_deathSpot.y);
    if (g_haveSpot) marker(t, "spot", g_spot.x, g_spot.y);
    t.put("end\n");
    shared::sendState(t);
}

// Script tick.
void tick() {
    if (!shared::g_phoneOn.load()) {
        if (g_pin) removePin();  // the map went off: its pin goes too
        return;
    }
    const Entity p = me();
    if (!exists(p)) return;  // loading
    PhoneCommand c;
    if (shared::takeCommand(&c)) apply(c, p);
    if (now() - g_lastState < kEvery) return;
    g_lastState = now();
    write(p);
}

// GG Extras switched off in Kerosene (its UI fiber: natives run).
void shutdown() { removePin(); }
}  // namespace phone
