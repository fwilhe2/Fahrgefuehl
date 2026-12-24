//! Where the autobahns go, and how far along them a place is.
//!
//! The course of a road is a formula of `t`, the way made straight ahead (the
//! world's −z, whatever the compass says there). The road winds, so it is
//! longer than that: [`Way::along`] measures it, and every distance anybody
//! gets to see, on a sign or in the corner of the screen, is that measure.
//!
//! What lies along a road is data. The first way, from Flensburg to Konstanz,
//! is made by hand (`data/flensburg-konstanz.ron`); the others come from real
//! maps by `tools/autobahnen.py` (`data/autobahnen.ron`): their cities, how
//! high the land is, limits, bridges, tunnels and junctions. All are at a
//! fifth of their length.

use std::sync::OnceLock;

use bevy::{math::DVec3, prelude::*};
use serde::Deserialize;

use crate::{country, junction::{self, Horn}, letters, sights::Sight};

/// So many of the real metres are one here, up as well as along.
pub const SCALE: f64 = 5.0;

/// A city on the way.
#[derive(Deserialize)]
pub struct Stop {
    pub name: String,
    /// From the beginning, on our road, km.
    pub km: f64,
    /// How much of a city one sees from the road, 0 to 1.
    size: f32,
    /// Longitude and latitude.
    at: (f32, f32),
}

/// An autobahn, or several one after the other, from one end to the other.
#[derive(Deserialize)]
pub struct Way {
    pub key: String,
    pub name: String,
    /// What lies beyond the border at either end, if it is a border.
    pub abroad: (String, String),
    /// Which autobahn it is from which km on.
    roads: Vec<(f64, String)>,
    /// The first and the last are only names on signs.
    places: Vec<Stop>,
    /// Its course on the map, a point every [`LINE`] km.
    line: Vec<(f32, f32)>,
    /// How high the land is in truth, m, every [`GROUND`] km.
    ground: Vec<f32>,
    /// The regions of `country` it leads through, each from which km on.
    regions: Vec<(f64, String)>,
    /// How much the road winds, climbs, and goes along with the wide swells of
    /// the land: from which km on, blending into the next.
    swings: Vec<(f64, (f64, f64, f64))>,
    pub bridges: Vec<Span>,
    pub tunnels: Vec<Tunnel>,
    /// Where one may not drive as one likes: from and to, km, and how fast, km/h.
    pub limits: Vec<(f64, f64, u32)>,
    /// Where the speed is measured, km, and in which direction.
    pub cameras: Vec<(f64, f32)>,
    /// Where other autobahns cross, and what that is called.
    pub crossings: Vec<(f64, String)>,
    /// Their `t`.
    #[serde(skip)]
    pub junctions: Vec<f64>,
    /// The slip roads, and the stretches that belong to junctions.
    #[serde(skip)]
    pub horns: Vec<Horn>,
    #[serde(skip)]
    pub zones: Vec<(f64, f64)>,
    pub sights: Vec<Sight>,
    /// Where there is a lake on the left, km from and to.
    #[serde(default)]
    lake: Option<(f64, f64)>,

    /// The `t` it begins at. Every way has its own stretch of the formula, so
    /// each has its own bends, woods and fields.
    #[serde(skip)]
    pub first: f64,
    /// The road's length from its beginning to every row of the table.
    #[serde(skip)]
    lengths: Vec<f64>,
    /// The regions again, as `country` counts them.
    #[serde(skip)]
    lands: Vec<(f64, usize)>,
}

const LINE: f64 = 1.6;
const GROUND: f64 = 0.4;
/// How far apart the ways begin: many pieces, and more than any is long.
const APART: f64 = 1172.0 * PIECE;

/// All the ways there are.
pub fn ways() -> &'static [Way] {
    static ALL: OnceLock<Vec<Way>> = OnceLock::new();
    ALL.get_or_init(|| {
        let read = "a file of ours, which the tests read";
        let mut all: Vec<Way> = vec![ron::from_str(include_str!("../data/flensburg-konstanz.ron")).expect(read)];
        all.extend(ron::from_str::<Vec<Way>>(include_str!("../data/autobahnen.ron")).expect(read));
        for (i, way) in all.iter_mut().enumerate() {
            way.first = i as f64 * APART;
            way.measure();
        }
        junction::build(&mut all);
        // The others are only names on a sign.
        for way in &mut all {
            way.junctions = way.crossings.iter().map(|c| way.at(c.0 * 1000.0)).collect();
        }
        all
    })
}

/// The way called that, or the first.
pub fn named(key: &str) -> usize {
    ways().iter().position(|w| w.key == key).unwrap_or(0)
}

/// A place by longitude and latitude on a flat map, x east and z south.
fn flat((east, north): (f32, f32)) -> Vec2 {
    Vec2::new(east * 0.63, -north)
}

/// What the map shows, from and to.
pub fn chart() -> (Vec2, Vec2) {
    (flat((5.9, 55.05)), flat((15.0, 47.3)))
}

/// Germany and its larger islands, each once round.
fn borders() -> Vec<Vec<Vec2>> {
    let rings: Vec<Vec<(f32, f32)>> = ron::from_str(include_str!("../data/germany.ron")).unwrap_or_default();
    rings.into_iter().map(|r| r.into_iter().map(flat).collect()).collect()
}

/// Bends and hills: how wide each wave swings and how long it is (over 2π), m,
/// and where it starts. Added up they never quite repeat.
const BENDS: [(f64, f64, f64); 3] = [(230.0, 910.0, 0.3), (85.0, 430.0, 1.1), (600.0, 5300.0, 2.0)];
const HILLS: [(f64, f64, f64); 3] = [(15.0, 720.0, 0.4), (6.0, 310.0, 2.2), (26.0, 4100.0, 5.0)];

fn wave((high, long, phase): (f64, f64, f64), t: f64) -> f64 {
    high * (t / long + phase).sin()
}

/// A bridge over a valley or a canal.
#[derive(Deserialize)]
pub struct Span {
    /// What it crosses.
    pub name: String,
    km: f64,
    /// Half its length, m.
    pub half: f64,
    /// How far the road climbs to it out of the plain, and how deep the
    /// valley is under that, m.
    lift: f64,
    depth: f64,
    /// Half the river's width, m.
    pub water: f64,
    /// Its middle's `t`.
    #[serde(skip)]
    pub middle: f64,
}

impl Span {
    /// How much higher the road is for it, `off` metres from its middle.
    fn rise(&self, off: f64) -> f64 {
        self.lift * (1.0 - smoothstep(150.0, 1300.0, off.abs()))
    }

    /// How far the ground is below the road, and below the country's own
    /// level.
    pub fn gap(&self, off: f64) -> (f64, f64) {
        let open = 1.0 - smoothstep(self.half - 90.0, self.half, off.abs());
        (open * (self.rise(off) + self.depth), open * self.depth)
    }
}

/// How long a piece of road is, m: tunnels begin and end with one.
pub const PIECE: f64 = 256.0;

#[derive(Deserialize)]
pub struct Tunnel {
    pub name: String,
    km: f64,
    /// How many pieces long.
    pub long: i64,
    /// How far the road goes down for it, and how high the hill over it is, m.
    pub dig: f64,
    pub hill: f64,
    /// Its middle's `t`.
    #[serde(skip)]
    pub middle: f64,
}

impl Tunnel {
    /// 1 in it, falling to 0 before it and after.
    pub fn deep(&self, off: f64) -> f64 {
        let half = self.long as f64 * PIECE / 2.0;
        1.0 - smoothstep(half + 20.0, half + 560.0, off.abs())
    }

    /// Its first piece.
    pub fn first(&self) -> i64 {
        (self.middle / PIECE).round() as i64 - self.long / 2
    }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The lake's level.
pub const LAKE: f32 = -7.0;

/// The table of lengths: from where to where of the way, and how far apart, m.
const TABLE: (f64, f64, f64) = (-60_000.0, 280_000.0, 32.0);

impl Way {
    /// Works out what the data doesn't say: lengths, and where along the
    /// formula everything is.
    fn measure(&mut self) {
        self.lands = self.regions.iter().map(|(km, name)| (*km, country::named(name))).collect();
        // Where a swing begins depends on the road's length, and that on how
        // it swings: three rounds, and nothing moves any more.
        let marks: Vec<f64> = self.swings.iter().map(|s| s.0 * 1000.0).collect();
        for round in 0..4 {
            for (i, mark) in marks.iter().enumerate() {
                self.swings[i].0 = if round == 0 { self.first + mark } else { self.at(*mark) };
            }
            self.lengths = self.table();
        }
        let of = |way: &Self, km: f64| way.at(km * 1000.0);
        let bridges: Vec<f64> = self.bridges.iter().map(|s| of(self, s.km)).collect();
        let tunnels: Vec<f64> = self.tunnels.iter().map(|s| (of(self, s.km) / PIECE).round() * PIECE).collect();
        let sights: Vec<f64> = self.sights.iter().map(|s| of(self, s.km)).collect();
        self.bridges.iter_mut().zip(bridges).for_each(|(s, t)| s.middle = t);
        self.tunnels.iter_mut().zip(tunnels).for_each(|(s, t)| s.middle = t);
        self.sights.iter_mut().zip(sights).for_each(|(s, t)| s.t = t);
    }

    /// The cities one can start from.
    pub fn stops(&self) -> &[Stop] {
        &self.places[1..self.places.len() - 1]
    }

    /// From where to where: the names of its ends.
    pub fn ends(&self) -> (&str, &str) {
        let stops = self.stops();
        (&stops[0].name, &stops[stops.len() - 1].name)
    }

    /// The whole way, km.
    pub fn length(&self) -> f64 {
        self.stops().last().unwrap().km
    }

    /// The next cities from `km` on, going `way`.
    pub fn next(&self, km: f64, way: f32) -> Vec<&Stop> {
        let ahead = |s: &&Stop| (s.km - km) * way as f64 > 0.4;
        if way > 0.0 { self.places.iter().filter(ahead).collect() } else { self.places.iter().rev().filter(ahead).collect() }
    }

    /// The autobahn's number at `km`.
    pub fn road(&self, km: f64) -> &str {
        &self.roads[self.roads.partition_point(|r| r.0 <= km).max(1) - 1].1
    }

    /// The region `km` lies in: which of `country`'s, and from where on it is.
    pub fn region(&self, km: f64) -> usize {
        self.lands[self.lands.partition_point(|r| r.0 <= km).max(1) - 1].1
    }

    pub fn lands(&self) -> &[(f64, usize)] {
        &self.lands
    }

    /// How much of a city there is at `km`, besides what the region has.
    pub fn town(&self, km: f64) -> f32 {
        self.stops().iter().map(|s| s.size * (1.0 - smoothstep(0.7, 2.3, (s.km - km).abs())) as f32).fold(0.0, f32::max)
    }

    /// Where on the flat map one is at `km`.
    pub fn on_map(&self, km: f64) -> Vec2 {
        if self.line.len() > 1 {
            let row = (km / LINE).clamp(0.0, (self.line.len() - 1) as f64);
            let i = (row as usize).min(self.line.len() - 2);
            return flat(self.line[i]).lerp(flat(self.line[i + 1]), (row - i as f64) as f32);
        }
        let i = self.places.partition_point(|s| s.km <= km).clamp(1, self.places.len() - 1);
        let (a, b) = (&self.places[i - 1], &self.places[i]);
        flat(a.at).lerp(flat(b.at), ((km - a.km) / (b.km - a.km)).clamp(0.0, 1.0) as f32)
    }

    /// Longitude and latitude at `km`.
    pub fn globe(&self, km: f64) -> (f32, f32) {
        let p = self.on_map(km);
        (p.x / 0.63, -p.y)
    }

    /// How the world lies: turns a direction on the map (x east, z south) into
    /// the world's, where the way as a whole goes along −z.
    pub fn compass(&self) -> Quat {
        let along = self.on_map(self.length()) - self.on_map(0.0);
        Quat::from_rotation_arc(Vec3::new(along.x, 0.0, along.y).normalize(), Vec3::NEG_Z)
    }

    fn swing(&self, t: f64) -> [f64; 3] {
        let i = self.swings.partition_point(|s| s.0 <= t).max(1) - 1;
        // Over the first four kilometres after its mark, or until the next.
        let room = self.swings.get(i + 1).map_or(4000.0, |next| (next.0 - self.swings[i].0).min(4000.0));
        let (now, before) = (self.swings[i].1, self.swings[i.max(1) - 1].1);
        let f = smoothstep(0.0, room, t - self.swings[i].0);
        [before.0 + (now.0 - before.0) * f, before.1 + (now.1 - before.1) * f, before.2 + (now.2 - before.2) * f]
    }

    /// How far aside the road is at `t` (the world's −z).
    pub fn aside(&self, t: f64) -> f64 {
        self.swing(t)[0] * BENDS.iter().map(|w| wave(*w, t)).sum::<f64>()
    }

    pub fn slant(&self, t: f64) -> f64 {
        self.aside(t + 0.5) - self.aside(t - 0.5)
    }

    pub fn height(&self, t: f64) -> f64 {
        let [_, near, wide] = self.swing(t);
        let mut y = self.level(t) + near * (wave(HILLS[0], t) + wave(HILLS[1], t)) + wide * wave(HILLS[2], t);
        for span in &self.bridges {
            y += span.rise(t - span.middle);
        }
        for tunnel in &self.tunnels {
            y -= tunnel.dig * tunnel.deep(t - tunnel.middle);
        }
        y
    }

    /// How high the land is there by the map, at our scale: smoothly through
    /// the heights measured.
    pub fn level(&self, t: f64) -> f64 {
        let last = self.ground.len() as i64 - 1;
        if last < 1 {
            return 0.0;
        }
        let row = (self.along(t) / 1000.0 / GROUND).clamp(0.0, last as f64);
        let i = (row as i64).min(last - 1);
        let f = row - i as f64;
        let h = |k: i64| self.ground[k.clamp(0, last) as usize] as f64;
        let (a, b, c, d) = (h(i - 1), h(i), h(i + 1), h(i + 2));
        // Level at either end, where the clamp stops it.
        let from = if i == 0 { 0.0 } else { (c - a) / 2.0 };
        let to = if i + 1 == last { 0.0 } else { (d - b) / 2.0 };
        let (f2, f3) = (f * f, f * f * f);
        (b * (2.0 * f3 - 3.0 * f2 + 1.0) + from * (f3 - 2.0 * f2 + f) + c * (3.0 * f2 - 2.0 * f3) + to * (f3 - f2)) / SCALE
    }

    /// The level of the river under a bridge.
    pub fn river(&self, span: &Span) -> f64 {
        self.height(span.middle) - span.lift - span.depth - 1.5
    }

    /// Whether there is water `u` right of the road, or its bank.
    pub fn wet(&self, t: f64, u: f32) -> bool {
        self.lake(t, u) > 0.15 || self.bridges.iter().any(|span| (t - span.middle).abs() < span.water + 32.0)
    }

    /// The limit at `km`, if there is any: the lowest that holds.
    pub fn limit(&self, km: f64) -> Option<u32> {
        self.limits.iter().filter(|(from, to, _)| (*from..*to).contains(&km)).map(|l| l.2).min()
    }

    /// Whether piece `k` runs underground.
    pub fn underground(&self, k: i64) -> bool {
        self.tunnels.iter().any(|tunnel| (tunnel.first()..tunnel.first() + tunnel.long).contains(&k))
    }

    /// Whether piece `k` is in the cutting before a tunnel, or in one.
    pub fn in_cutting(&self, k: i64) -> bool {
        (k - 2..=k + 2).any(|k| self.underground(k))
    }

    /// Whether piece `k` has some of a bridge in it.
    pub fn on_bridge(&self, k: i64) -> bool {
        let middle = (k as f64 + 0.5) * PIECE;
        self.bridges.iter().any(|span| (middle - span.middle).abs() < span.half + PIECE / 2.0)
    }

    /// The lake on the left: how much of it there is `u` right of the road.
    pub fn lake(&self, t: f64, u: f32) -> f32 {
        let Some((from, to)) = self.lake else { return 0.0 };
        let km = self.along(t) / 1000.0;
        let shore = smoothstep(from, from + 1.2, km) * (1.0 - smoothstep(to - 1.5, to, km));
        (shore * smoothstep(55.0, 120.0, -u as f64) * (1.0 - smoothstep(3300.0, 4300.0, -u as f64))) as f32
    }

    /// Where the lake is, from and to.
    pub fn lake_reach(&self) -> Option<(f64, f64)> {
        self.lake.map(|(from, to)| (self.at(from * 1000.0), self.at(to * 1000.0)))
    }

    /// The land's own height without its near hills, which the country shares
    /// with the road.
    pub fn swell(&self, t: f64) -> f64 {
        self.level(t) + self.swing(t)[2] * wave(HILLS[2], t)
    }

    /// Along the road, level.
    pub fn forward(&self, t: f64) -> DVec3 {
        DVec3::new(self.slant(t), 0.0, -1.0).normalize()
    }

    fn table(&self) -> Vec<f64> {
        let (from, to, step) = TABLE;
        let long = |t: f64| (1.0 + self.slant(self.first + t).powi(2)).sqrt();
        let mut lengths = vec![0.0f64];
        let mut before = long(from);
        for i in 0..((to - from) / step) as usize {
            let t = from + i as f64 * step;
            // Simpson's rule: the road is smooth, this is good to a millimetre.
            let after = long(t + step);
            lengths.push(lengths[i] + step / 6.0 * (before + 4.0 * long(t + step / 2.0) + after));
            before = after;
        }
        let zero = lengths[(-from / step) as usize];
        lengths.iter_mut().for_each(|s| *s -= zero);
        lengths
    }

    /// How long the road is up to `t`, m. Straight on beyond the table.
    pub fn along(&self, t: f64) -> f64 {
        let lengths = &self.lengths;
        let t = t - self.first;
        let row = ((t - TABLE.0) / TABLE.2).clamp(0.0, (lengths.len() - 1) as f64);
        let i = (row as usize).min(lengths.len() - 2);
        lengths[i] + (lengths[i + 1] - lengths[i]) * (row - i as f64) + (t - TABLE.0 - row * TABLE.2)
    }

    /// The `t` that is `s` metres along the road.
    pub fn at(&self, s: f64) -> f64 {
        let lengths = &self.lengths;
        let last = lengths.len() - 1;
        self.first
            + if s <= lengths[0] {
                TABLE.0 + s - lengths[0]
            } else if s >= lengths[last] {
                TABLE.0 + last as f64 * TABLE.2 + s - lengths[last]
            } else {
                let i = lengths.partition_point(|l| *l <= s) - 1;
                TABLE.0 + TABLE.2 * (i as f64 + (s - lengths[i]) / (lengths[i + 1] - lengths[i]))
            }
    }

}

/// The country, all its roads, and some stretches of them (from and to which
/// km) with their cities. `to` says where in the picture a point of the map
/// is, 0 to 1 each way.
pub fn map_image(own: &[(&Way, f64, f64)], to: impl Fn(Vec2) -> Vec2) -> Image {
    const SIZE: usize = 340;
    let place = |p: Vec2| to(p) * SIZE as f32;
    // How far every pixel is from the nearest of some lines, near them.
    let near = |lines: Vec<Vec<Vec2>>| {
        const REACH: f32 = 4.0;
        let mut far = vec![f32::MAX; SIZE * SIZE];
        for line in lines {
            for w in line.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (low, high) = (a.min(b) - REACH, (a.max(b) + REACH).min(Vec2::splat(SIZE as f32 - 1.0)));
                for y in low.y.max(0.0) as usize..=high.y.max(0.0) as usize {
                    for x in low.x.max(0.0) as usize..=high.x.max(0.0) as usize {
                        let p = Vec2::new(x as f32, y as f32) + 0.5;
                        let f = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                        let d = &mut far[y * SIZE + x];
                        *d = d.min(p.distance(a.lerp(b, f)));
                    }
                }
            }
        }
        far
    };
    let course = |&(way, from, to): &(&Way, f64, f64)| {
        let (from, to) = (from.min(to).max(0.0), from.max(to).min(way.length()));
        (0..=((to - from).max(0.0) / LINE) as usize + 1).map(|k| place(way.on_map((from + k as f64 * LINE).min(to)))).collect::<Vec<_>>()
    };
    let mut rings: Vec<Vec<Vec2>> = borders().into_iter().map(|r| r.into_iter().map(place).collect()).collect();
    for ring in &mut rings {
        ring.push(ring[0]);
    }
    let (net, mine) = (near(ways().iter().map(|w| course(&(w, 0.0, w.length()))).collect()), near(own.iter().map(course).collect()));
    let edge = near(rings.clone());
    let towns: Vec<(Vec2, f32)> = own.iter().flat_map(|(w, a, b)| w.stops().iter().filter(move |s| (a.min(*b) - 0.5..=a.max(*b) + 0.5).contains(&s.km))).map(|s| (place(flat(s.at)), 2.0 + 2.0 * s.size)).collect();
    letters::picture(SIZE as u32, |uv| {
        let p = uv * SIZE as f32;
        let i = (p.y as usize).min(SIZE - 1) * SIZE + (p.x as usize).min(SIZE - 1);
        let inside = rings.iter().any(|ring| ring.windows(2).filter(|w| (w[0].y > p.y) != (w[1].y > p.y) && p.x < w[0].x + (w[1].x - w[0].x) * (p.y - w[0].y) / (w[1].y - w[0].y)).count() % 2 == 1);
        if towns.iter().any(|(at, size)| p.distance(*at) < *size) {
            [1.0, 1.0, 1.0, 1.0]
        } else if mine[i] < 1.7 {
            [0.55, 0.78, 1.0, 1.0]
        } else if edge[i] < 1.3 {
            [0.85, 0.85, 0.85, 0.9]
        } else if net[i] < 0.8 {
            [0.42, 0.52, 0.66, 0.8]
        } else if inside {
            [0.45, 0.55, 0.42, 0.45]
        } else {
            [0.0; 4]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks the road in small steps and compares with the measure.
    #[test]
    fn the_measure_is_the_length_of_the_road() {
        for way in [&ways()[0], ways().last().unwrap()] {
            let place = |t: f64| DVec3::new(way.aside(way.first + t), 0.0, -t);
            for from in [0.0, 47_000.0, 150_000.0] {
                let walked: f64 = (0..20_000).map(|i| place(from + i as f64).distance(place(from + i as f64 + 1.0))).sum();
                let measured = way.along(way.first + from + 20_000.0) - way.along(way.first + from);
                assert!((walked - measured).abs() < 0.5, "{walked} m walked, {measured} m measured");
            }
            for s in [-70_000.0, 0.0, 1.0, 123_456.0, 400_000.0] {
                assert!((way.along(way.at(s)) - s).abs() < 0.001, "{s}");
            }
        }
    }

    /// What the files say about every way makes sense.
    #[test]
    fn the_ways_are_in_order() {
        assert!(ways().len() > 12);
        let mut cities = std::collections::HashSet::new();
        for way in ways() {
            let (name, end) = (&way.name, way.length());
            assert!((30.0..APART / 1000.0 - 20.0).contains(&end), "{name} is {end} km long");
            assert!(way.places.windows(2).all(|w| w[1].km - w[0].km > 0.9) && way.stops()[0].km == 0.0, "{name}: cities");
            assert!(way.regions.windows(2).all(|w| w[1].0 - w[0].0 > 2.0 * country::BLEND) && way.regions[0].0 == 0.0, "{name}: regions");
            assert!(way.limits.iter().all(|l| l.0 < l.1 && l.1 <= end && (60..=130).contains(&l.2)), "{name}: limits");
            for (km, _) in &way.cameras {
                assert!(way.limit(*km).is_some(), "{name}: a camera at km {km}, but no limit");
            }
            // Bridges and tunnels leave each other room.
            for span in &way.bridges {
                for tunnel in &way.tunnels {
                    let gap = (span.middle - tunnel.middle).abs() - span.half - tunnel.long as f64 * PIECE / 2.0;
                    assert!(gap > 500.0, "{name}: {} and {} are {gap} m apart", span.name, tunnel.name);
                }
            }
            for sight in &way.sights {
                assert!(!way.on_bridge((sight.t / PIECE).floor() as i64) && !way.in_cutting((sight.t / PIECE).floor() as i64), "{name}: a sight at km {} in the way", sight.km);
            }
            for text in way.places.iter().map(|p| &p.name).chain(way.crossings.iter().map(|c| &c.1)).chain(way.regions.iter().map(|r| &r.1)).chain([&way.abroad.0, &way.abroad.1]) {
                assert!(text.chars().all(|c| c == ' ' || letters::known(c)), "{name}: no letters for {text}");
            }
            cities.extend(way.stops().iter().map(|s| s.name.as_str()));
        }
        for city in ["BERLIN", "HAMBURG", "MÜNCHEN", "KÖLN", "FRANKFURT", "STUTTGART", "DÜSSELDORF", "LEIPZIG", "DORTMUND", "ESSEN", "BREMEN", "DRESDEN", "HANNOVER", "NÜRNBERG", "DUISBURG"] {
            assert!(cities.contains(city), "no way leads past {city}");
        }
    }
}
