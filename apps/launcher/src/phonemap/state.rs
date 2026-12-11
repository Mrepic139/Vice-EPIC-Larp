//! What GG Extras writes for the phone map (`state.txt`), read strictly, and
//! the trail of where the player went this session, as the phone fetches it.
//!
//! `state.txt`, written about five times a second while the map is on:
//!
//! ```text
//! larp-phone-map 1
//! seq 812
//! player -1210.5 342.0 31.2 1.571
//! vehicle 1 23.4
//! clock 21 40
//! waypoint 800.0 -1500.0
//! pin -300.0 410.0
//! marker car -1190.0 330.5
//! end
//! ```
//!
//! Heading in radians (0 faces +y, turning toward -x), speed in m/s. Lines
//! after the first may come in any order; unknown ones are skipped. A file
//! without `player` and the closing `end` is not used.

use std::fmt::Write as _;

/// The farthest from the map's centre a coordinate may be (metres).
pub const WORLD: f32 = 30_000.0;
/// The largest `state.txt` read.
pub const MAX_STATE_BYTES: usize = 4096;
/// At most this many markers are kept from one file.
pub const MAX_MARKERS: usize = 16;
const MAX_LINES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerKind {
    /// The vehicle you last drove (when you are not in it).
    Car,
    /// Where you last died this session.
    Death,
    /// The spot GG Extras' "Save this spot" keeps.
    Spot,
}

impl MarkerKind {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "car" => Some(Self::Car),
            "death" => Some(Self::Death),
            "spot" => Some(Self::Spot),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Car => "car",
            Self::Death => "death",
            Self::Spot => "spot",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub kind: MarkerKind,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameState {
    pub seq: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
    pub in_vehicle: bool,
    pub speed: f32,
    pub clock: Option<(u8, u8)>,
    pub waypoint: Option<(f32, f32)>,
    pub pin: Option<(f32, f32)>,
    pub markers: Vec<Marker>,
}

fn coord(s: &str) -> Option<f32> {
    let v: f32 = s.parse().ok()?;
    (v.is_finite() && v.abs() <= WORLD).then_some(v)
}

fn height(s: &str) -> Option<f32> {
    let v: f32 = s.parse().ok()?;
    (v.is_finite() && (-2_000.0..=10_000.0).contains(&v)).then_some(v)
}

/// A heading folded into -pi..pi.
fn heading(s: &str) -> Option<f32> {
    let v: f32 = s.parse().ok()?;
    if !v.is_finite() || v.abs() > 1_000.0 {
        return None;
    }
    let tau = std::f32::consts::TAU;
    let mut h = v.rem_euclid(tau);
    if h > std::f32::consts::PI {
        h -= tau;
    }
    Some(h)
}

/// `state.txt`'s text, or None when it is not a whole, sane file.
pub fn parse_state(text: &str) -> Option<GameState> {
    if text.len() > MAX_STATE_BYTES {
        return None;
    }
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next()? != "larp-phone-map 1" {
        return None;
    }
    let mut state = GameState {
        seq: 0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
        heading: 0.0,
        in_vehicle: false,
        speed: 0.0,
        clock: None,
        waypoint: None,
        pin: None,
        markers: Vec::new(),
    };
    let (mut player, mut ended) = (false, false);
    for (n, line) in lines.enumerate() {
        if n >= MAX_LINES || ended {
            return None;
        }
        let mut words = line.split_ascii_whitespace();
        let key = words.next()?;
        let args: Vec<&str> = words.collect();
        let pair = |a: &[&str]| -> Option<(f32, f32)> {
            match a {
                [x, y] => Some((coord(x)?, coord(y)?)),
                _ => None,
            }
        };
        match key {
            "seq" => state.seq = args.first()?.parse().ok()?,
            "player" => {
                let [x, y, z, h] = args[..] else { return None };
                (state.x, state.y, state.z) = (coord(x)?, coord(y)?, height(z)?);
                state.heading = heading(h)?;
                player = true;
            }
            "vehicle" => {
                let [on, speed] = args[..] else { return None };
                state.in_vehicle = match on {
                    "1" => true,
                    "0" => false,
                    _ => return None,
                };
                let v: f32 = speed.parse().ok()?;
                state.speed = if v.is_finite() {
                    v.clamp(0.0, 300.0)
                } else {
                    return None;
                };
            }
            "clock" => {
                let [h, m] = args[..] else { return None };
                let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
                state.clock = (h < 24 && m < 60).then_some((h, m));
            }
            "waypoint" => state.waypoint = Some(pair(&args)?),
            "pin" => state.pin = Some(pair(&args)?),
            "marker" => {
                let [kind, x, y] = args[..] else { return None };
                if state.markers.len() < MAX_MARKERS {
                    state.markers.push(Marker {
                        kind: MarkerKind::parse(kind)?,
                        x: coord(x)?,
                        y: coord(y)?,
                    });
                }
            }
            "end" if args.is_empty() => ended = true,
            _ => {}
        }
    }
    (player && ended).then_some(state)
}

/// A point of the trail: where, and whether in a vehicle; `gap` when the
/// line from the point before is not drawn (a teleport, a new start).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailPoint {
    pub x: f32,
    pub y: f32,
    pub in_vehicle: bool,
    pub gap: bool,
}

/// Where the player went this session, one point every few metres. The
/// phone fetches it in pieces by index, so a long drive costs a phone that
/// joins late a few polls, not one huge answer.
#[derive(Debug, Default)]
pub struct Trail {
    /// The index of `points[0]`: the oldest are dropped past [`Trail::MAX`].
    base: usize,
    points: Vec<TrailPoint>,
}

impl Trail {
    pub const MAX: usize = 20_000;
    const DROP: usize = 5_000;
    /// A move longer than this between two samples is a jump, not a drive.
    const JUMP: f32 = 300.0;

    pub fn add(&mut self, x: f32, y: f32, in_vehicle: bool) {
        let gap = match self.points.last() {
            Some(last) => {
                let d = (x - last.x).hypot(y - last.y);
                let step = if in_vehicle { 6.0 } else { 3.0 };
                if d < step {
                    return;
                }
                d > Self::JUMP
            }
            None => true,
        };
        if self.points.len() >= Self::MAX {
            self.points.drain(..Self::DROP);
            self.base += Self::DROP;
            if let Some(first) = self.points.first_mut() {
                first.gap = true;
            }
        }
        self.points.push(TrailPoint {
            x,
            y,
            in_vehicle,
            gap,
        });
    }

    /// One past the newest point's index.
    pub fn end(&self) -> usize {
        self.base + self.points.len()
    }

    /// Up to `max` points from index `from` (from the oldest kept when
    /// `from` was dropped): the index of the first given, and the points.
    pub fn since(&self, from: usize, max: usize) -> (usize, &[TrailPoint]) {
        let start = from.clamp(self.base, self.end());
        let at = start - self.base;
        let to = (at + max).min(self.points.len());
        (start, &self.points[at..to])
    }
}

/// The state the phone polls for, as JSON: the latest state (or none yet),
/// how old it is, and the trail from `since`.
pub fn state_json(
    state: Option<&GameState>,
    age_secs: Option<f32>,
    trail: &Trail,
    since: usize,
) -> String {
    const PER_POLL: usize = 1_500;
    let mut j = String::with_capacity(512);
    let live = matches!(age_secs, Some(a) if a < 3.0) && state.is_some();
    let _ = write!(j, "{{\"live\":{live}");
    if let Some(a) = age_secs {
        let _ = write!(j, ",\"age\":{:.1}", a.min(99_999.0));
    }
    if let Some(s) = state {
        let _ = write!(
            j,
            ",\"p\":[{:.1},{:.1},{:.1},{:.3}],\"car\":{},\"speed\":{:.1}",
            s.x, s.y, s.z, s.heading, s.in_vehicle, s.speed
        );
        if let Some((h, m)) = s.clock {
            let _ = write!(j, ",\"clock\":\"{h:02}:{m:02}\"");
        }
        let point = |j: &mut String, name: &str, p: Option<(f32, f32)>| {
            if let Some((x, y)) = p {
                let _ = write!(j, ",\"{name}\":[{x:.1},{y:.1}]");
            }
        };
        point(&mut j, "wp", s.waypoint);
        point(&mut j, "pin", s.pin);
        j.push_str(",\"marks\":[");
        for (i, m) in s.markers.iter().enumerate() {
            let comma = if i > 0 { "," } else { "" };
            let _ = write!(j, "{comma}[\"{}\",{:.1},{:.1}]", m.kind.as_str(), m.x, m.y);
        }
        j.push(']');
    }
    let (start, points) = trail.since(since, PER_POLL);
    let _ = write!(
        j,
        ",\"trail\":{{\"from\":{start},\"next\":{},\"pts\":[",
        start + points.len()
    );
    for (i, p) in points.iter().enumerate() {
        let comma = if i > 0 { "," } else { "" };
        let flags = u8::from(p.in_vehicle) | (u8::from(p.gap) << 1);
        let _ = write!(j, "{comma}{:.1},{:.1},{flags}", p.x, p.y);
    }
    j.push_str("]}}");
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "larp-phone-map 1\nseq 812\nplayer -1210.5 342.0 31.2 1.571\nvehicle 1 23.4\n\
                        clock 21 40\nwaypoint 800.0 -1500.0\npin -300 410\nmarker car -1190.0 330.5\n\
                        marker death 12 13\nend\n";

    #[test]
    fn a_whole_state_file_is_read() {
        let s = parse_state(GOOD).expect("good file");
        assert_eq!(s.seq, 812);
        assert_eq!((s.x, s.y, s.z), (-1210.5, 342.0, 31.2));
        assert!((s.heading - 1.571).abs() < 1e-6);
        assert!(s.in_vehicle);
        assert_eq!(s.speed, 23.4);
        assert_eq!(s.clock, Some((21, 40)));
        assert_eq!(s.waypoint, Some((800.0, -1500.0)));
        assert_eq!(s.pin, Some((-300.0, 410.0)));
        assert_eq!(s.markers.len(), 2);
        assert_eq!(s.markers[0].kind, MarkerKind::Car);
        // Windows line ends and blank lines change nothing; unknown lines are skipped.
        let crlf = GOOD
            .replace('\n', "\r\n\r\n")
            .replace("end", "future 1 2 3\r\nend");
        assert_eq!(parse_state(&crlf), Some(s));
    }

    #[test]
    fn a_broken_or_hostile_state_file_is_not_used() {
        let cut = &GOOD[..GOOD.len() - 4];
        for bad in [
            "",
            "larp-phone-map 2\nplayer 0 0 0 0\nend\n",
            "LARP-PHONE-MAP 1\nplayer 0 0 0 0\nend\n",
            "larp-phone-map 1\nend\n", // no player
            cut,                       // no end: half written
            "larp-phone-map 1\nplayer 0 0 0 0\nend\nplayer 1 1 1 1\n", // past the end
            "larp-phone-map 1\nplayer NaN 0 0 0\nend\n",
            "larp-phone-map 1\nplayer inf 0 0 0\nend\n",
            "larp-phone-map 1\nplayer 40000 0 0 0\nend\n", // off the world
            "larp-phone-map 1\nplayer 0 0 99999 0\nend\n",
            "larp-phone-map 1\nplayer 0 0 0\nend\n", // a number short
            "larp-phone-map 1\nplayer 0 0 0 0 0\nend\n", // one too many
            "larp-phone-map 1\nplayer 0 0 0 0\nvehicle 2 1\nend\n",
            "larp-phone-map 1\nplayer 0 0 0 0\nmarker ufo 1 1\nend\n",
            "larp-phone-map 1\nplayer 0 0 0 0\nwaypoint 1\nend\n",
            "larp-phone-map 1\nplayer 0 0 0 0\nseq -1\nend\n",
            "larp-phone-map 1\nplayer 0x10 0 0 0\nend\n",
        ] {
            assert_eq!(parse_state(bad), None, "{bad:?}");
        }
        let long = format!(
            "larp-phone-map 1\nplayer 0 0 0 0\n{}end\n",
            "x\n".repeat(80)
        );
        assert_eq!(parse_state(&long), None, "too many lines");
        let big = format!(
            "larp-phone-map 1\nplayer 0 0 0 0\n# {}\nend\n",
            "a".repeat(5000)
        );
        assert_eq!(parse_state(&big), None, "too big");
    }

    #[test]
    fn values_are_folded_into_their_ranges() {
        let s =
            parse_state("larp-phone-map 1\nplayer 0 0 0 7.0\nvehicle 0 9000\nclock 25 61\nend\n")
                .expect("ok");
        assert!((s.heading - (7.0 - std::f32::consts::TAU)).abs() < 1e-5);
        assert_eq!(s.speed, 300.0);
        assert_eq!(s.clock, None, "an impossible time is dropped, not the file");
        let many: String = (0..30).map(|i| format!("marker spot {i} {i}\n")).collect();
        let s = parse_state(&format!("larp-phone-map 1\nplayer 0 0 0 0\n{many}end\n")).expect("ok");
        assert_eq!(s.markers.len(), MAX_MARKERS);
    }

    #[test]
    fn the_trail_keeps_a_point_every_few_metres_and_marks_jumps() {
        let mut t = Trail::default();
        t.add(0.0, 0.0, true);
        t.add(2.0, 0.0, true); // too close
        t.add(10.0, 0.0, true);
        t.add(1000.0, 0.0, true); // a teleport
        t.add(1004.0, 0.0, false); // on foot: a shorter step counts
        t.add(1006.0, 0.0, false); // too close on foot too
        let (start, pts) = t.since(0, 100);
        assert_eq!(start, 0);
        let got: Vec<(f32, bool, bool)> = pts.iter().map(|p| (p.x, p.in_vehicle, p.gap)).collect();
        assert_eq!(
            got,
            [
                (0.0, true, true),
                (10.0, true, false),
                (1000.0, true, true),
                (1004.0, false, false)
            ]
        );
        assert_eq!(t.end(), 4);
        let (start, pts) = t.since(2, 1);
        assert_eq!((start, pts.len(), pts[0].x), (2, 1, 1000.0));
        assert_eq!(t.since(99, 10).1.len(), 0);
    }

    #[test]
    fn a_long_trail_drops_its_oldest_points_and_late_phones_start_from_what_is_kept() {
        let mut t = Trail::default();
        for i in 0..(Trail::MAX + 10) {
            t.add(i as f32 * 10.0, 0.0, true);
        }
        assert_eq!(t.end(), Trail::MAX + 10);
        let (start, pts) = t.since(0, 5);
        assert_eq!(start, Trail::DROP);
        assert!(pts[0].gap, "the line does not reach back to dropped points");
        assert_eq!(pts[0].x, Trail::DROP as f32 * 10.0);
    }

    #[test]
    fn the_json_holds_the_state_and_a_piece_of_the_trail() {
        let s = parse_state(GOOD).expect("ok");
        let mut t = Trail::default();
        t.add(1.0, 2.0, false);
        t.add(11.0, 2.0, true);
        let j = state_json(Some(&s), Some(0.25), &t, 1);
        assert_eq!(
            j,
            "{\"live\":true,\"age\":0.2,\"p\":[-1210.5,342.0,31.2,1.571],\"car\":true,\"speed\":23.4,\
             \"clock\":\"21:40\",\"wp\":[800.0,-1500.0],\"pin\":[-300.0,410.0],\
             \"marks\":[[\"car\",-1190.0,330.5],[\"death\",12.0,13.0]],\
             \"trail\":{\"from\":1,\"next\":2,\"pts\":[11.0,2.0,1]}}"
        );
        let stale = state_json(Some(&s), Some(9.0), &t, 0);
        assert!(stale.starts_with("{\"live\":false,\"age\":9.0,"), "{stale}");
        let none = state_json(None, None, &Trail::default(), 0);
        assert_eq!(
            none,
            "{\"live\":false,\"trail\":{\"from\":0,\"next\":0,\"pts\":[]}}"
        );
    }
}
