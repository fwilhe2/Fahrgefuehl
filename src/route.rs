//! Where the autobahn goes, and how far along it a place is.
//!
//! The course is a formula of `t`, the way made due south (the world's −z).
//! The road winds, so it is longer than that: [`along`] measures it, and
//! every distance anybody gets to see, on a sign or in the corner of the
//! screen, is that measure.

//!
//! It is the way from Flensburg to Konstanz, down the A7 and from Würzburg
//! the A81, at a fifth of its length: about an hour's drive.

use std::sync::OnceLock;

use bevy::{math::DVec3, prelude::*};

use crate::letters;

/// A city on the way.
pub struct Stop {
    pub name: &'static str,
    /// From Flensburg, on our road, km.
    pub km: f64,
    /// Longitude and latitude.
    at: (f32, f32),
}

const fn stop(name: &'static str, real: f64, east: f32, north: f32) -> Stop {
    Stop { name, km: real / 5.0, at: (east, north) }
}

/// From north to south, with how far they are from Flensburg in truth. The
/// first and the last are only names on signs.
const PLACES: [Stop; 19] = [
    stop("KOLDING", -80.0, 9.47, 55.49),
    stop("FLENSBURG", 0.0, 9.35, 54.78),
    stop("SCHLESWIG", 35.0, 9.50, 54.52),
    stop("RENDSBURG", 62.0, 9.70, 54.30),
    stop("NEUMÜNSTER", 95.0, 9.93, 54.07),
    stop("HAMBURG", 160.0, 9.93, 53.55),
    stop("SOLTAU", 235.0, 9.90, 52.99),
    stop("HANNOVER", 310.0, 9.90, 52.37),
    stop("HILDESHEIM", 340.0, 10.00, 52.15),
    stop("GÖTTINGEN", 425.0, 9.87, 51.54),
    stop("KASSEL", 470.0, 9.53, 51.31),
    stop("FULDA", 575.0, 9.72, 50.55),
    stop("WÜRZBURG", 675.0, 9.98, 49.79),
    stop("HEILBRONN", 775.0, 9.27, 49.14),
    stop("STUTTGART", 825.0, 9.05, 48.78),
    stop("ROTTWEIL", 925.0, 8.60, 48.17),
    stop("SINGEN", 985.0, 8.84, 47.76),
    stop("KONSTANZ", 1015.0, 9.17, 47.66),
    stop("ZÜRICH", 1085.0, 8.54, 47.37),
];

/// The cities one can start from.
pub fn stops() -> &'static [Stop] {
    &PLACES[1..PLACES.len() - 1]
}

/// The whole way, km.
pub fn length() -> f64 {
    stops().last().unwrap().km
}

/// The next cities from `km` on, going `way`.
pub fn next(km: f64, way: f32) -> Vec<&'static Stop> {
    let ahead = |s: &&Stop| (s.km - km) * way as f64 > 0.4;
    if way > 0.0 { PLACES.iter().filter(ahead).collect() } else { PLACES.iter().rev().filter(ahead).collect() }
}

/// A place by longitude and latitude on a flat map, x east and z south.
fn flat((east, north): (f32, f32)) -> Vec2 {
    Vec2::new(east * 0.63, -north)
}

/// Where on that map one is at `km`.
pub fn on_map(km: f64) -> Vec2 {
    let i = PLACES.partition_point(|s| s.km <= km).clamp(1, PLACES.len() - 1);
    let (a, b) = (&PLACES[i - 1], &PLACES[i]);
    flat(a.at).lerp(flat(b.at), ((km - a.km) / (b.km - a.km)).clamp(0.0, 1.0) as f32)
}

/// What the map shows, from and to.
pub fn chart() -> (Vec2, Vec2) {
    (flat((5.9, 55.05)), flat((15.0, 47.3)))
}

/// Germany's border, roughly, once round.
const BORDER: [(f32, f32); 70] = [
    (8.65, 54.90), (9.45, 54.82), (10.03, 54.50), (10.15, 54.35), (11.05, 54.42), (11.10, 54.05), (10.85, 53.95), (11.50, 54.00), (12.10, 54.18),
    (12.55, 54.45), (13.40, 54.68), (13.70, 54.35), (13.75, 54.05), (14.20, 53.90), (14.25, 53.70), (14.40, 53.20), (14.15, 52.85), (14.60, 52.55),
    (14.55, 52.30), (14.75, 52.05), (14.60, 51.80), (15.00, 51.30), (14.85, 50.90), (14.30, 51.00), (13.50, 50.70), (12.90, 50.42), (12.30, 50.20),
    (12.10, 50.30), (12.50, 49.90), (12.40, 49.75), (12.90, 49.35), (13.80, 48.80), (13.45, 48.55), (12.75, 48.10), (13.00, 47.70), (12.20, 47.60),
    (11.20, 47.40), (10.45, 47.45), (10.20, 47.35), (9.75, 47.58), (9.20, 47.64), (8.60, 47.62), (8.45, 47.75), (7.60, 47.57), (7.60, 48.10),
    (8.10, 48.95), (7.40, 49.17), (6.55, 49.40), (6.40, 49.50), (6.10, 50.05), (6.25, 50.50), (6.00, 50.75), (6.20, 51.40), (5.95, 51.85),
    (6.80, 51.95), (7.05, 52.25), (7.05, 52.65), (7.20, 53.00), (7.20, 53.30), (7.10, 53.62), (7.90, 53.72), (8.10, 53.45), (8.35, 53.45),
    (8.50, 53.85), (8.75, 53.88), (9.15, 53.85), (8.85, 54.05), (8.65, 54.30), (8.95, 54.50), (8.70, 54.70),
];

/// The country, the road and its cities. `place` says where on the map a
/// point of the picture is, 0 to 1 each way.
pub fn map_image(place: impl Fn(Vec2) -> Vec2) -> Image {
    let border: Vec<Vec2> = BORDER.iter().map(|p| flat(*p)).collect();
    let road: Vec<Vec2> = stops().iter().map(|s| flat(s.at)).collect();
    let to = |p: Vec2, a: Vec2, b: Vec2| p.distance(a.lerp(b, ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0)));
    letters::picture(340, |uv| {
        let p = place(uv);
        let mut inside = false;
        let mut edge = f32::MAX;
        for (i, a) in border.iter().enumerate() {
            let b = border[(i + 1) % border.len()];
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                inside = !inside;
            }
            edge = edge.min(to(p, *a, b));
        }
        let line = road.windows(2).map(|w| to(p, w[0], w[1])).fold(f32::MAX, f32::min);
        let city = road.iter().map(|c| p.distance(*c)).fold(f32::MAX, f32::min);
        if city < 0.10 {
            [1.0, 1.0, 1.0, 1.0]
        } else if line < 0.045 {
            [0.55, 0.78, 1.0, 1.0]
        } else if edge < 0.035 {
            [0.85, 0.85, 0.85, 0.9]
        } else if inside {
            [0.45, 0.55, 0.42, 0.45]
        } else {
            [0.0; 4]
        }
    })
}

/// Bends and hills: how wide each wave swings and how long it is (over 2π), m,
/// and where it starts. Added up they never quite repeat.
const BENDS: [(f64, f64, f64); 3] = [(230.0, 910.0, 0.3), (85.0, 430.0, 1.1), (600.0, 5300.0, 2.0)];
const HILLS: [(f64, f64, f64); 3] = [(15.0, 720.0, 0.4), (6.0, 310.0, 2.2), (26.0, 4100.0, 5.0)];

/// How much the road winds, climbs, and goes along with the wide swells of
/// the land: from `t` in km on, blending into the next.
const SWINGS: [(f64, [f64; 3]); 13] = [
    (0.0, [0.60, 0.30, 0.20]),
    (28.0, [0.55, 0.10, 0.10]),
    (38.0, [0.60, 0.35, 0.25]),
    (52.0, [0.45, 0.15, 0.15]),
    (66.0, [0.85, 0.75, 0.80]),
    (86.0, [1.15, 1.25, 1.60]),
    (101.0, [1.05, 1.15, 1.60]),
    (118.0, [0.90, 0.90, 1.20]),
    (137.0, [0.80, 0.75, 0.90]),
    (150.0, [0.90, 0.95, 1.10]),
    (163.0, [1.00, 1.05, 1.50]),
    (180.0, [0.80, 0.50, 0.60]),
    (190.0, [0.60, 0.12, 0.10]),
];

fn swing(t: f64) -> [f64; 3] {
    let km = t / 1000.0;
    let i = SWINGS.partition_point(|s| s.0 <= km).max(1) - 1;
    // Over the first four kilometres after its mark.
    let (now, before) = (SWINGS[i].1, SWINGS[i.max(1) - 1].1);
    let f = ((km - SWINGS[i].0) / 4.0).clamp(0.0, 1.0);
    let f = f * f * (3.0 - 2.0 * f);
    std::array::from_fn(|k| before[k] + (now[k] - before[k]) * f)
}

fn wave((high, long, phase): (f64, f64, f64), t: f64) -> f64 {
    high * (t / long + phase).sin()
}

/// How far aside the road is `t` metres along (the world's −z).
pub fn aside(t: f64) -> f64 {
    swing(t)[0] * BENDS.iter().map(|w| wave(*w, t)).sum::<f64>()
}

pub fn slant(t: f64) -> f64 {
    aside(t + 0.5) - aside(t - 0.5)
}

pub fn height(t: f64) -> f64 {
    let [_, near, wide] = swing(t);
    let mut y = near * (wave(HILLS[0], t) + wave(HILLS[1], t)) + wide * wave(HILLS[2], t);
    for (span, middle) in spans() {
        y += span.rise(t - middle);
    }
    for (tunnel, middle) in tunnels() {
        y -= tunnel.dig * tunnel.deep(t - middle);
    }
    y
}

/// A bridge over a valley or a canal.
pub struct Span {
    /// What it crosses.
    pub name: &'static str,
    km: f64,
    /// Half its length, m.
    pub half: f64,
    /// How far the road climbs to it out of the plain, and how deep the
    /// valley is under that, m.
    raise: f64,
    pub depth: f64,
    /// Half the river's width, m.
    pub water: f64,
}

const fn span(name: &'static str, km: f64, half: f64, raise: f64, depth: f64, water: f64) -> Span {
    Span { name, km, half, raise, depth, water }
}

const SPANS: [Span; 8] = [
    span("NORD-OSTSEE-KANAL", 13.4, 430.0, 36.0, 2.0, 55.0),
    span("WERRA", 91.7, 350.0, 0.0, 46.0, 24.0),
    span("FULDA", 97.6, 340.0, 0.0, 42.0, 20.0),
    span("SINN", 121.0, 400.0, 0.0, 50.0, 11.0),
    span("MAIN", 137.0, 400.0, 0.0, 34.0, 46.0),
    span("KOCHER", 150.6, 460.0, 0.0, 58.0, 12.0),
    span("NECKAR", 156.0, 330.0, 0.0, 24.0, 32.0),
    span("NECKAR", 183.4, 330.0, 0.0, 56.0, 11.0),
];

impl Span {
    /// How much higher the road is for it, `off` metres from its middle.
    fn rise(&self, off: f64) -> f64 {
        self.raise * (1.0 - smoothstep(150.0, 1300.0, off.abs()))
    }

    /// How far the ground is below the road, and below the country's own
    /// level.
    pub fn gap(&self, off: f64) -> (f64, f64) {
        let open = 1.0 - smoothstep(self.half - 90.0, self.half, off.abs());
        (open * (self.rise(off) + self.depth), open * self.depth)
    }

    /// The river's level.
    pub fn level(&self, middle: f64) -> f64 {
        height(middle) - self.raise - self.depth - 1.5
    }
}

/// Whether there is water `u` right of the road, or its bank.
pub fn wet(t: f64, u: f32) -> bool {
    lake(t, u) > 0.15 || spans().iter().any(|(span, middle)| (t - middle).abs() < span.water + 32.0)
}

/// Where one may not drive as one likes: from and to, km, and how fast, km/h.
pub const LIMITS: [(f64, f64, u32); 9] = [
    (12.6, 14.2, 100),
    (28.0, 36.4, 120),
    (32.8, 34.0, 80),
    (61.0, 63.4, 120),
    (93.0, 95.0, 100),
    (134.0, 136.2, 120),
    (159.0, 168.6, 120),
    (166.6, 167.8, 80),
    (196.4, 197.2, 100),
];

/// The limit at `km`, if there is any: the lowest that holds.
pub fn limit(km: f64) -> Option<u32> {
    LIMITS.iter().filter(|(from, to, _)| (*from..*to).contains(&km)).map(|l| l.2).min()
}

/// Where the speed is measured, km, and in which direction.
pub const CAMERAS: [(f64, f32); 8] = [(13.9, 1.0), (30.2, 1.0), (35.1, 1.0), (31.0, -1.0), (94.3, 1.0), (135.6, -1.0), (161.2, 1.0), (164.4, -1.0)];

/// How long a piece of road is, m: tunnels begin and end with one.
pub const PIECE: f64 = 256.0;

pub struct Tunnel {
    pub name: &'static str,
    km: f64,
    /// How many pieces long.
    pub long: i64,
    /// How far the road goes down for it, and how high the hill over it is, m.
    pub dig: f64,
    pub hill: f64,
}

const TUNNELS: [Tunnel; 3] = [
    Tunnel { name: "ELBTUNNEL", km: 33.4, long: 4, dig: 19.0, hill: 0.0 },
    Tunnel { name: "ENGELBERGTUNNEL", km: 167.2, long: 4, dig: 0.0, hill: 19.0 },
    Tunnel { name: "HOHENTWIEL", km: 196.8, long: 2, dig: 0.0, hill: 15.0 },
];

impl Tunnel {
    /// 1 in it, falling to 0 before it and after.
    pub fn deep(&self, off: f64) -> f64 {
        let half = self.long as f64 * PIECE / 2.0;
        1.0 - smoothstep(half + 20.0, half + 560.0, off.abs())
    }

    /// Its first piece.
    pub fn first(&self, middle: f64) -> i64 {
        (middle / PIECE).round() as i64 - self.long / 2
    }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The bridges, each with its middle's `t`.
pub fn spans() -> &'static [(Span, f64)] {
    static ALL: OnceLock<Vec<(Span, f64)>> = OnceLock::new();
    ALL.get_or_init(|| SPANS.into_iter().map(|s| { let t = at(s.km * 1000.0); (s, t) }).collect())
}

/// The tunnels, each with its middle's `t`.
pub fn tunnels() -> &'static [(Tunnel, f64)] {
    static ALL: OnceLock<Vec<(Tunnel, f64)>> = OnceLock::new();
    ALL.get_or_init(|| TUNNELS.into_iter().map(|s| { let t = (at(s.km * 1000.0) / PIECE).round() * PIECE; (s, t) }).collect())
}

/// Whether piece `k` runs underground.
pub fn underground(k: i64) -> bool {
    tunnels().iter().any(|(tunnel, middle)| (tunnel.first(*middle)..tunnel.first(*middle) + tunnel.long).contains(&k))
}

/// Whether piece `k` is in the cutting before a tunnel, or in one.
pub fn in_cutting(k: i64) -> bool {
    (k - 2..=k + 2).any(underground)
}

/// Whether piece `k` has some of a bridge in it.
pub fn on_bridge(k: i64) -> bool {
    let middle = (k as f64 + 0.5) * PIECE;
    spans().iter().any(|(span, at)| (middle - at).abs() < span.half + PIECE / 2.0)
}

/// The lake on the left at the end of the way: how much of it there is `u`
/// right of the road, and its level.
pub const LAKE: f32 = -7.0;

pub fn lake(t: f64, u: f32) -> f32 {
    let km = along(t) / 1000.0;
    let shore = smoothstep(199.0, 200.2, km) * (1.0 - smoothstep(206.5, 208.0, km));
    (shore * smoothstep(55.0, 120.0, -u as f64) * (1.0 - smoothstep(3300.0, 4300.0, -u as f64))) as f32
}

/// The wide swells alone, which the country shares with the road.
pub fn swell(t: f64) -> f64 {
    swing(t)[2] * wave(HILLS[2], t)
}

/// Along the road, level.
pub fn forward(t: f64) -> DVec3 {
    DVec3::new(slant(t), 0.0, -1.0).normalize()
}

/// The table of lengths: from where to where, and how far apart, m.
const TABLE: (f64, f64, f64) = (-60_000.0, 280_000.0, 32.0);

/// The road's length from `t` = 0 to every row of the table.
fn table() -> &'static Vec<f64> {
    static LENGTHS: OnceLock<Vec<f64>> = OnceLock::new();
    LENGTHS.get_or_init(|| {
        let (from, to, step) = TABLE;
        let long = |t: f64| (1.0 + slant(t).powi(2)).sqrt();
        let mut lengths = vec![0.0f64];
        for i in 0..((to - from) / step) as usize {
            let t = from + i as f64 * step;
            // Simpson's rule: the road is smooth, this is good to a millimetre.
            lengths.push(lengths[i] + step / 6.0 * (long(t) + 4.0 * long(t + step / 2.0) + long(t + step)));
        }
        let zero = lengths[(-from / step) as usize];
        lengths.iter_mut().for_each(|s| *s -= zero);
        lengths
    })
}

/// How long the road is up to `t`, m. Straight on beyond the table.
pub fn along(t: f64) -> f64 {
    let lengths = table();
    let row = ((t - TABLE.0) / TABLE.2).clamp(0.0, (lengths.len() - 1) as f64);
    let i = (row as usize).min(lengths.len() - 2);
    lengths[i] + (lengths[i + 1] - lengths[i]) * (row - i as f64) + (t - TABLE.0 - row * TABLE.2)
}

/// The `t` that is `s` metres along the road.
pub fn at(s: f64) -> f64 {
    let lengths = table();
    let last = lengths.len() - 1;
    if s <= lengths[0] {
        return TABLE.0 + s - lengths[0];
    }
    if s >= lengths[last] {
        return TABLE.0 + last as f64 * TABLE.2 + s - lengths[last];
    }
    let i = lengths.partition_point(|l| *l <= s) - 1;
    TABLE.0 + TABLE.2 * (i as f64 + (s - lengths[i]) / (lengths[i + 1] - lengths[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks the road in small steps and compares with the measure.
    #[test]
    fn the_measure_is_the_length_of_the_road() {
        let place = |t: f64| DVec3::new(aside(t), 0.0, -t);
        for from in [0.0, 47_000.0, 150_000.0] {
            let walked: f64 = (0..20_000).map(|i| place(from + i as f64).distance(place(from + i as f64 + 1.0))).sum();
            let measured = along(from + 20_000.0) - along(from);
            assert!((walked - measured).abs() < 0.5, "{walked} m walked, {measured} m measured");
        }
        for s in [-70_000.0, 0.0, 1.0, 123_456.0, 400_000.0] {
            assert!((along(at(s)) - s).abs() < 0.001, "{s}");
        }
    }
}
