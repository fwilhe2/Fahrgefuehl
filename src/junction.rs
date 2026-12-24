//! Junctions: how one gets from one autobahn onto another, or back the way
//! one came.
//!
//! Every way has a world of its own, and the land round it. So a slip road
//! leads through a covered bend: it leaves the one way in a flat curve to the
//! right, and goes on in a tighter one under a roof, the same at every
//! junction there is. In its middle one sees neither end. There the car, and
//! all that moves, is taken from the one world to the same spot of the same
//! bend in the other, between two steps of the physics, and comes out at the
//! side of the other way.
//!
//! Both halves are called horns here: one side of a way's, seen outward from
//! the road. An exit's is driven outward, an entry's inward, and both turn
//! right.

use bevy::{math::DVec3, prelude::*};
use serde::Deserialize;

use crate::{
    autobahn::{locate, on_road},
    route::{PIECE, Way},
};

/// The lane beside the others before it leaves them, m; how long it is on the
/// open curve; and how long under the roof, in the middle of which the worlds
/// change.
pub const LANE: f64 = 200.0;
pub const OPEN: f64 = 130.0;
pub const ROOFED: f64 = 260.0;
/// How far from the road's middle the lane is, and how the two curves bend, m.
const BESIDE: f64 = 14.4;
const FLAT: f64 = 400.0;
pub const TIGHT: f64 = 180.0;
/// Where the rail between the road and the slip road begins again.
pub const GORE: f64 = 72.0;
/// Half the bend's width between its walls.
pub const WIDE: f32 = 4.9;
/// How fast one should take it, km/h.
pub const CALM: u32 = 80;

/// Where the horns leave the way, from the junction's middle; and how much of
/// the way a junction needs either side, m.
const FIRST: f64 = 672.0;
const SECOND: f64 = 400.0;
const ROOM: f64 = FIRST + LANE + 8.0;
const ROOM_TO_TURN: f64 = SECOND + LANE + 8.0;

/// Half a slip road.
pub struct Horn {
    /// The `t` where it bends away from the road.
    pub nose: f64,
    /// Which side of the road: that of those who drive so, 1 or −1.
    pub side: f64,
    /// Which way along the road it bends.
    pub out: f64,
    pub exit: bool,
    /// The other half: which way's, and which of its horns.
    pub pair: (usize, usize),
    /// What the signs say: the junction, the other way's number, where it
    /// leads.
    pub name: String,
    pub number: String,
    pub toward: Vec<String>,
    /// Back the same way one came.
    pub turns: bool,
    /// Where the roof begins, which way it goes on there, and which way it
    /// bends; all level.
    mouth: DVec3,
    ahead: DVec3,
    away: DVec3,
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Horn {
    /// How far from the road's middle its own is, `y` metres past the nose.
    pub fn off(y: f64) -> f64 {
        BESIDE + y.max(0.0).powi(2) / (2.0 * FLAT)
    }

    /// Half its width on the open curve.
    pub fn half(y: f64) -> f64 {
        1.6 + 2.0 * smooth(0.0, 60.0, y)
    }

    /// Its middle, and the way outward, level. Up to [`OPEN`] `y` counts along
    /// the road, from there on along the bend.
    pub fn at(&self, w: &Way, y: f64) -> (DVec3, DVec3) {
        if y > OPEN {
            let (sin, cos) = ((y - OPEN) / TIGHT).sin_cos();
            return (self.mouth + (self.ahead * sin + self.away * (1.0 - cos)) * TIGHT, self.ahead * cos + self.away * sin);
        }
        let place = |y: f64| on_road(w, self.nose + self.out * y, self.side as f32 * Self::off(y) as f32);
        let t = self.nose + self.out * y;
        // Level by the time it gets under the roof.
        let high = self.mouth.y + (w.height(t) - self.mouth.y) * (1.0 - smooth(GORE, OPEN, y));
        (place(y).with_y(high), (place(y + 0.5) - place(y - 0.5)).with_y(0.0).normalize())
    }

    /// A place beside its middle: `aside` metres further from the road.
    pub fn beside(&self, w: &Way, y: f64, aside: f64) -> DVec3 {
        // As long as it is one with the road, straight across that.
        if y <= GORE {
            return on_road(w, self.nose + self.out * y, (self.side * (Self::off(y) + aside)) as f32);
        }
        let (at, out) = self.at(w, y);
        at + self.from_road(out) * aside
    }

    /// Square to the way outward, away from the road.
    pub fn from_road(&self, out: DVec3) -> DVec3 {
        out.cross(DVec3::Y) * self.side * self.out
    }

    /// How far a place is round the bend, and how far from its middle, if it
    /// is anywhere near.
    fn round(&self, p: DVec3) -> (f64, f64) {
        let v = p - (self.mouth + self.away * TIGHT);
        (v.dot(self.ahead).atan2(-v.dot(self.away)) * TIGHT, TIGHT - v.with_y(0.0).length())
    }

    /// Where on it a place is: `y`, and how far aside; if it is on it.
    pub fn find(&self, w: &Way, p: DVec3) -> Option<(f64, f64)> {
        if (-p.z - self.nose).abs() > 520.0 {
            return None;
        }
        let (s, aside) = self.round(p);
        if (0.0..ROOFED + 20.0).contains(&s) && aside.abs() < 7.0 {
            return Some((OPEN + s, aside));
        }
        let (t, u) = locate(w, p);
        let y = (t - self.nose) * self.out;
        let aside = u as f64 * self.side - Self::off(y);
        ((-LANE..OPEN + 1.0).contains(&y) && aside.abs() < 5.5).then_some((y, aside))
    }

    /// How far a place of the land is from it, and how high it is there.
    /// `t` and `u` as the land counts them.
    pub fn near(&self, w: &Way, p: DVec3, t: f64, u: f64) -> (f64, f64) {
        let (s, aside) = self.round(p);
        let bend = if (0.0..ROOFED).contains(&s) {
            aside.abs()
        } else {
            let end = self.at(w, OPEN + ROOFED).0;
            (p - self.mouth).with_y(0.0).length().min((p - end).with_y(0.0).length())
        };
        let y = (t - self.nose) * self.out;
        let open = if u * self.side > 0.0 { (u * self.side - Self::off(y)).abs() + (-20.0 - y).max(y - OPEN).max(0.0) } else { f64::MAX };
        if open < bend { (open, self.at(w, y.clamp(-20.0, OPEN)).0.y) } else { (bend, self.mouth.y) }
    }

    /// Its bend as `Roof` needs it: the middle of the circle, the way in, the
    /// way it bends.
    pub fn bend(&self) -> (DVec3, DVec3, DVec3) {
        (self.mouth + self.away * TIGHT, self.ahead, self.away)
    }

    /// Where the worlds change, and the way a car goes there.
    pub fn middle(&self, w: &Way) -> (DVec3, DVec3) {
        let (at, out) = self.at(w, OPEN + ROOFED / 2.0);
        (at, if self.exit { out } else { -out })
    }
}

impl Way {
    /// The horns whose land or road reaches to `t`.
    pub fn horns_by(&self, t: f64) -> impl Iterator<Item = &Horn> {
        // Mostly there are none: ask the few zones first.
        let any = self.zones.iter().any(|z| (z.0 - 300.0..z.1 + 300.0).contains(&t));
        self.horns.iter().filter(move |h| any && (t - h.nose).abs() < 480.0)
    }

    /// How far a place of the land is from the next slip road.
    pub fn slip(&self, t: f64, u: f32) -> f64 {
        let x = self.aside(t) + u as f64 * (1.0 + self.slant(t).powi(2)).sqrt();
        self.horns_by(t).map(|h| h.near(self, DVec3::new(x, 0.0, -t), t, u as f64).0).fold(f64::MAX, f64::min)
    }

    /// Whether piece `k` belongs to a junction.
    pub fn at_junction(&self, k: i64) -> bool {
        let (from, to) = (k as f64 * PIECE, (k + 1) as f64 * PIECE);
        self.zones.iter().any(|z| z.0 < to && from < z.1)
    }

    /// The lane beside the others at `t`, if there is one on that side.
    pub fn lane_beside(&self, t: f64, side: f32) -> bool {
        self.horns.iter().any(|h| h.side == side as f64 && (-LANE..32.0).contains(&((t - h.nose) * h.out)))
    }

    /// Where the rail is left out.
    pub fn open_beside(&self, t: f64, side: f32) -> bool {
        self.horns.iter().any(|h| h.side == side as f64 && (0.0..GORE).contains(&((t - h.nose) * h.out)))
    }

    /// Where a sign beside the road may stand: before a slip road instead of
    /// on it.
    pub fn clear_of_slips(&self, t: f64, side: f32) -> f64 {
        self.horns.iter().find(|h| h.side == side as f64 && (-6.0..OPEN + 40.0).contains(&((t - h.nose) * h.out))).map_or(t, |h| h.nose - 12.0 * h.out)
    }
}

/// A junction in `data/junctions.ron`.
#[derive(Deserialize)]
struct Meet(String, (String, f64), (String, f64));

/// Finds room for every junction and builds the horns.
pub fn build(all: &mut [Way]) {
    let meets: Vec<Meet> = ron::from_str(include_str!("../data/junctions.ron")).expect("a file of ours, which the tests read");
    let index = |all: &[Way], key: &str| all.iter().position(|w| w.key == key);
    // What each way needs: which junction, where it should be, how much room.
    let mut wishes: Vec<Vec<(usize, f64)>> = all.iter().map(|_| Vec::new()).collect();
    for (n, Meet(_, a, b)) in meets.iter().enumerate() {
        for (key, km) in [a, b] {
            if let Some(i) = index(all, key) {
                wishes[i].push((n, all[i].at(km * 1000.0)));
            }
        }
    }
    let mut places: Vec<Vec<(usize, f64)>> = Vec::new();
    // Where to turn: the middle, and the exit's name.
    let mut turns: Vec<Vec<(f64, String)>> = Vec::new();
    for (i, w) in all.iter().enumerate() {
        let mut taken = obstacles(w);
        let mut place = |wish: f64, room: f64, reach: f64| {
            let wish = (wish / 8.0).round() * 8.0;
            let steps = (reach / 64.0) as i64;
            let free = (0..=2 * steps).map(|n| wish + 64.0 * if n % 2 == 0 { -(n / 2) } else { n / 2 + 1 } as f64).find(|c| taken.iter().all(|(a, b)| c + room < *a || c - room > *b))?;
            taken.push((free - room, free + room));
            Some(free)
        };
        let mut here = Vec::new();
        // Beyond either end, for those who missed all else.
        for (km, city) in [(-1.3, 0), (w.length() + 1.3, w.stops().len() - 1)] {
            if let Some(c) = place(w.at(km * 1000.0), ROOM_TO_TURN, 9000.0) {
                here.push((c, format!("AUSFAHRT {}", w.stops()[city].name)));
            }
        }
        wishes[i].sort_by(|a, b| a.1.total_cmp(&b.1));
        let mine: Vec<(usize, f64)> = wishes[i].iter().filter_map(|(n, t)| Some((*n, place(*t, ROOM, 5000.0)?))).collect();
        // On a long way without, one can turn at a city.
        let mut middles: Vec<f64> = mine.iter().map(|p| p.1).chain(here.iter().map(|h| h.0)).collect();
        middles.sort_by(f64::total_cmp);
        for pair in middles.windows(2) {
            let n = ((pair[1] - pair[0]) / 9000.0) as i64;
            for k in 1..=n {
                let t = pair[0] + (pair[1] - pair[0]) * k as f64 / (n + 1) as f64;
                let km = w.along(t) / 1000.0;
                let Some(city) = w.stops().iter().min_by(|a, b| (a.km - km).abs().total_cmp(&(b.km - km).abs())) else { continue };
                // By the city, if it is not far.
                let wish = if (city.km - km).abs() < 3.0 { w.at((city.km - 0.3) * 1000.0) } else { t };
                if let Some(c) = place(wish, ROOM_TO_TURN, 2500.0) {
                    here.push((c, format!("AUSFAHRT {}", city.name)));
                }
            }
        }
        places.push(mine);
        turns.push(here);
    }

    // Exit and entry together, so each knows the other.
    let join = |all: &mut [Way], from: (usize, f64, f64), to: (usize, f64, f64), name: &str, turns: bool| {
        let pair = [(to.0, all[to.0].horns.len() + (from.0 == to.0) as usize), (from.0, all[from.0].horns.len())];
        for (n, (way, nose, side)) in [from, to].into_iter().enumerate() {
            let exit = n == 0;
            let out = if exit { side } else { -side };
            let w = &all[way];
            // Where it gets under the roof, as `at` has it up to there.
            let place = |y: f64| on_road(w, nose + out * y, (side * Horn::off(y)) as f32);
            let mouth = place(OPEN).with_y(w.height(nose + out * OPEN));
            let ahead = (place(OPEN + 0.5) - place(OPEN - 0.5)).with_y(0.0).normalize();
            let away = ahead.cross(DVec3::Y) * side * out;
            let other = &all[to.0];
            let km = other.along(to.1) / 1000.0;
            let mut toward: Vec<String> = other.next(km, to.2 as f32).into_iter().filter(|s| (0.0..=other.length()).contains(&s.km)).map(|s| s.name.clone()).collect();
            if toward.len() > 2 {
                toward = vec![toward[0].clone(), toward[toward.len() - 1].clone()];
            }
            if toward.is_empty() {
                toward.push(if to.2 > 0.0 { other.ends().1 } else { other.ends().0 }.to_string());
            }
            let horn = Horn { nose, side, out, exit, pair: pair[n], name: name.into(), number: other.road(km).into(), toward, turns, mouth, ahead, away };
            all[way].horns.push(horn);
        }
    };
    for (n, Meet(name, a, b)) in meets.iter().enumerate() {
        let spot = |all: &[Way], key: &str| index(all, key).and_then(|i| places[i].iter().find(|p| p.0 == n).map(|p| (i, p.1)));
        let (Some(a), Some(b)) = (spot(all, &a.0), spot(all, &b.0)) else { continue };
        for ((i, c), (j, d)) in [(a, b), (b, a)] {
            all[i].zones.push((c - ROOM, c + ROOM));
            all[i].crossings.retain(|x| x.1 != *name);
            for way in [1.0, -1.0] {
                for then in [1.0, -1.0] {
                    let nose = c - way * if then > 0.0 { FIRST } else { SECOND };
                    let entry = d + then * if way > 0.0 { FIRST } else { SECOND };
                    join(all, (i, nose, way), (j, entry, then), name, false);
                }
            }
        }
    }
    for (i, here) in turns.into_iter().enumerate() {
        for (c, name) in here {
            all[i].zones.push((c - ROOM_TO_TURN, c + ROOM_TO_TURN));
            for way in [1.0, -1.0] {
                join(all, (i, c - way * SECOND, way), (i, c - way * SECOND, -way), &name, true);
            }
        }
    }
}

/// Where no junction can be, from and to.
fn obstacles(w: &Way) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = w.tunnels.iter().map(|t| (t.middle, t.long as f64 * PIECE / 2.0 + 560.0)).map(|(m, r)| (m - r, m + r)).collect();
    all.extend(w.bridges.iter().map(|s| (s.middle - s.half - PIECE, s.middle + s.half + PIECE)));
    all.extend(w.sights.iter().filter(|s| s.aside.abs() - s.hill.1 < 290.0).map(|s| (s.t, s.hill.1.max(70.0) as f64)).map(|(t, r)| (t - r, t + r)));
    all.extend(w.lake_reach());
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::ways;

    #[test]
    fn every_junction_has_found_room() {
        let meets: Vec<Meet> = ron::from_str(include_str!("../data/junctions.ron")).unwrap();
        for Meet(name, a, b) in &meets {
            for ((key, km), (other, _)) in [(a, b), (b, a)] {
                let w = ways().iter().find(|w| w.key == *key).unwrap_or_else(|| panic!("no way {key}"));
                let to = ways().iter().position(|w| w.key == *other).unwrap();
                let mine: Vec<&Horn> = w.horns.iter().filter(|h| h.name == *name && h.pair.0 == to).collect();
                assert_eq!(mine.len(), 8, "{name} on {}", w.name);
                let middle = w.along(mine.iter().map(|h| h.nose).sum::<f64>() / 8.0) / 1000.0;
                assert!((middle - km).abs() < 4.0, "{name} is at km {middle:.1} of {}, not {km}", w.name);
            }
        }
        for w in ways() {
            let ends = |h: &&Horn| h.turns && h.exit;
            assert!(w.horns.iter().filter(ends).any(|h| h.nose > w.at(w.length() * 1000.0) && h.side > 0.0), "{}: no way back from its end", w.name);
            assert!(w.horns.iter().filter(ends).any(|h| h.nose < w.first && h.side < 0.0), "{}: no way back from its beginning", w.name);
        }
    }

    /// Both halves know each other, and bend alike.
    #[test]
    fn the_halves_fit() {
        for (i, w) in ways().iter().enumerate() {
            for (n, horn) in w.horns.iter().enumerate() {
                let to = &ways()[horn.pair.0];
                let other = &to.horns[horn.pair.1];
                assert!(other.pair == (i, n) && other.exit != horn.exit && other.name == horn.name, "{} on {}", horn.name, w.name);
                if !horn.exit {
                    continue;
                }
                let ((a, along), (b, then)) = (horn.middle(w), other.middle(to));
                let right = |d: DVec3| d.cross(DVec3::Y);
                for off in [-100.0, -40.0, 30.0, 100.0] {
                    let (p, q) = (horn.at(w, OPEN + ROOFED / 2.0 + off).0 - a, other.at(to, OPEN + ROOFED / 2.0 - off).0 - b);
                    let gap = Vec3::new((p.dot(along) - q.dot(then)) as f32, (p.y - q.y) as f32, (p.dot(right(along)) - q.dot(right(then))) as f32);
                    assert!(gap.length() < 0.01, "{}: {gap} apart at {off}", horn.name);
                }
            }
        }
    }

    /// One finds back to where one is, and the curve has no corners.
    #[test]
    fn a_horn_is_smooth() {
        for w in [&ways()[0], &ways()[4]] {
            for horn in &w.horns {
                let mut before: Option<(DVec3, DVec3)> = None;
                for n in 0..590 {
                    let y = n as f64 - 199.0;
                    let (at, out) = horn.at(w, y);
                    let (found, aside) = horn.find(w, at).unwrap_or_else(|| panic!("{}: lost at {y}", horn.name));
                    assert!((found - y).abs() < 0.6 && aside.abs() < 0.3, "{}: {y} became {found}, {aside}", horn.name);
                    if let Some((p, d)) = before {
                        assert!(p.distance(at) < 1.2 && d.angle_between(out) < 0.012, "{}: a corner at {y}", horn.name);
                    }
                    before = Some((at, out));
                }
            }
        }
    }
}
