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
    near * (wave(HILLS[0], t) + wave(HILLS[1], t)) + wide * wave(HILLS[2], t)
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
