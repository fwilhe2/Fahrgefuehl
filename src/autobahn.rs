//! The autobahn: three lanes and a hard shoulder each way, often no speed
//! limit, and other people on it.
//!
//! Where the road goes is a formula (see `route`), so any piece of it can be
//! built from nothing but its way and its number, and is the same each time.
//! Pieces are built on other threads ahead of the car and dropped behind
//! it. So that they can go on for ever, the world has a floating origin, as
//! in tranquility: `f32` is only good to a millimetre for some kilometres,
//! so what is drawn and simulated never strays far from zero. [`Road`] says
//! in `f64` where that zero is, and whenever the car has gone two
//! kilometres from it everything is moved back at once, bodies, camera and
//! marks on the road alike, between two steps of the physics.

use std::{collections::HashMap, f32::consts::{FRAC_PI_2, TAU}};

use avian3d::prelude::*;
use bevy::{
    ecs::system::SystemParam,
    light::NotShadowCaster,
    math::{DVec2, DVec3},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use bevy_transform_interpolation::{RotationEasingState, TranslationEasingState};

use crate::{
    car::{CarInput, CarSpec, CarState, Layer, Meadow, RoadGrip, drive, reset_cars},
    circuit::steer_to,
    controls::{Bot, Player},
    country::{self, Country, Growing, country},
    damage::{self, Damage},
    game::{Banner, Game, Mode},
    hud::{Notes, OnMap},
    juice,
    junction::{CALM, Horn, LANE, OPEN, ROOFED, TIGHT, WIDE},
    landmarks::{self, Rotor},
    letters,
    level::{self, Build, Level, Part},
    navi::{self, Navi},
    particles::{self, Stays},
    roadside::{self, Shines},
    route::{self, PIECE, Way},
    scenery,
    shapes::{Shape, srgb},
    sights,
    sky::{self, Shelter},
    slips,
    view::Chase,
    weather::Weather,
    tempomat::Tempomat,
    textures::{fbm, hash, noise},
    trees::{self, Growth},
};

/// How many pieces of road there are ahead and behind.
const AHEAD: i64 = 15;
const BEHIND: i64 = 3;
/// The car may be this far from the origin before it moves, m; it moves in
/// multiples of `GRAIN`, which textures repeat in.
const LEASH: f32 = 2048.0;
const GRAIN: f64 = 256.0;

/// The lanes' middles from the road's middle, left to right, m; the paint
/// between and beside them; the hard shoulder; the asphalt's edge; the rail.
const LANES: [f32; 3] = [3.3, 7.05, 10.8];
const DASHES: [f32; 2] = [5.17, 8.92];
const LINES: [f32; 2] = [1.35, 12.75];
const SHOULDER: f32 = 14.4;
const EDGE: f32 = 16.0;
const RAIL: f32 = 16.7;

/// The lights on high things, for aeroplanes.
const RED: Vec3 = Vec3::new(3.0, 0.10, 0.05);

/// A point of the road in the world: `u` right of its middle.
pub fn on_road(w: &Way, t: f64, u: f32) -> DVec3 {
    let f = w.forward(t);
    DVec3::new(w.aside(t), w.height(t), -t) + f.cross(DVec3::Y) * u as f64
}

/// How far along and how far right of the middle a place in the world is.
pub fn locate(w: &Way, world: DVec3) -> (f64, f32) {
    let mut t = -world.z;
    // The road slants: a few steps to the point straight across.
    for _ in 0..4 {
        t += (world - on_road(w, t, 0.0)).with_y(0.0).dot(w.forward(t)) / (1.0 + w.slant(t).powi(2)).sqrt();
    }
    (t, (world - on_road(w, t, 0.0)).dot(w.forward(t).cross(DVec3::Y)) as f32)
}

/// The land beside the road: `u` metres right of it (measured square to
/// it), on the row `t`. Returns the place's x, too. Where there is a tunnel
/// this is the land over it.
fn land(w: &Way, t: f64, u: f32) -> (f64, f32) {
    ground(w, t, u, w.underground((t / PIECE).floor() as i64))
}

/// The same, over a tunnel or not: both, where one begins.
fn ground(w: &Way, t: f64, u: f32, over: bool) -> (f64, f32) {
    let slant = w.slant(t);
    let s = (1.0 + slant * slant).sqrt();
    let x = w.aside(t) + u as f64 * s;
    let across = w.height(t + (u as f64).clamp(-150.0, 150.0) * slant / s) as f32;
    let d = u.abs();
    let c = lie(w, t);
    let p = Vec2::new(x as f32, -t as f32);
    let rolling = fbm(p.x / 330.0, p.y / 330.0, 0, 3, 41);
    let ridge = 1.0 - (2.0 * fbm(p.x / 1300.0 + 9.0, p.y / 1300.0, 0, 4, 77) - 1.0).abs();
    let mut wild = w.swell(t) as f32 + c.rolling * (rolling - 0.42) + c.ridge * smoothstep(500.0, 1800.0, d) * ridge.powi(3);
    // Just under the asphalt, a shallow ditch, then away into the country.
    let mut side = across - 0.5 - 0.9 * smoothstep(17.5, 23.0, d) + 0.8 * smoothstep(25.0, 34.0, d);
    // Into a tunnel the road goes through a cutting.
    for tunnel in &w.tunnels {
        let deep = tunnel.deep(t - tunnel.middle);
        if deep > 0.0 {
            let lift = ((tunnel.dig + tunnel.hill) * deep) as f32;
            side += lift * if over { 1.0 } else { smoothstep(18.5, 21.0 + 1.7 * lift, d) };
            wild += (tunnel.hill * deep) as f32 * (1.0 - smoothstep(500.0, 1500.0, d));
        }
    }
    for sight in &w.sights {
        if sight.hill.0 == 0.0 || (t - sight.t).abs() > 700.0 {
            continue;
        }
        let off = Vec2::new((t - sight.t) as f32, u - sight.aside).length();
        if off < sight.hill.1 + 28.0 {
            wild += sights::hill(sight.hill, off);
        }
    }
    let mut river = None;
    for span in &w.bridges {
        let off = t - span.middle;
        if off.abs() < span.half {
            let (under, valley) = span.gap(off);
            side -= under as f32;
            wild -= valley as f32;
            river = Some((w.river(span) as f32, span.water as f32, off.abs() as f32));
        }
    }
    let mut y = side + (wild - side) * smoothstep(32.0, 260.0, d);
    if let Some((level, wide, off)) = river {
        // Banks above the water, and a bed below it.
        y = y.max(level + 1.0) * smoothstep(wide, wide + 40.0, off) + (level - 4.0) * (1.0 - smoothstep(wide, wide + 40.0, off));
    }
    let lake = w.lake(t, u);
    if lake > 0.0 {
        y += (route::LAKE - 5.0 - y) * lake;
    } else if u < 0.0 && d > 32.0 && w.lake(t, -1000.0) > 0.0 {
        y = y.max(route::LAKE + 1.0);
    }
    // Round a slip road it is level, just under it: the land's rows are wide
    // apart out there. The nearest counts the most.
    let (mut sum, mut all, mut most) = (0.0f64, 0.0f64, 0.0f32);
    for horn in w.horns_by(t) {
        let (far, high) = horn.near(w, DVec3::new(x, 0.0, -t), t, u as f64);
        let much = (1.0 - smoothstep(62.0, 150.0, far as f32)) * smoothstep(20.0, 30.0, u * horn.side as f32);
        let weight = much as f64 / (far * far + 25.0);
        (sum, all, most) = (sum + weight * (high - 0.85), all + weight, most.max(much));
    }
    if most > 0.0 {
        y += ((sum / all) as f32 - y) * most;
    }
    (x, y)
}

/// The land's character `t` along.
fn lie(w: &Way, t: f64) -> Country {
    country(w, w.along(t) / 1000.0)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the render's and the physics' zero is in the world (x and z), and
/// the pieces of road there are now.
#[derive(Resource)]
pub struct Road {
    pub way: &'static Way,
    pub origin: DVec2,
    /// Where the drive began, and which way.
    begin: (f64, f32),
    pieces: HashMap<i64, Piece>,
    /// On a slip road: the way it leads to, and its first pieces.
    next: Option<(usize, HashMap<i64, Piece>)>,
}

enum Piece {
    Building(Task<Plan>),
    Here(Vec<Entity>),
}

impl Default for Road {
    fn default() -> Self {
        Self::from_km(&route::ways()[0], 0.0, 1.0)
    }
}

impl Road {
    /// A road whose zero is near a place on it.
    fn from_km(w: &'static Way, km: f64, way: f32) -> Self {
        let t = w.at(km * 1000.0);
        Self { way: w, origin: (on_road(w, t, 0.0).xz() / GRAIN).round() * GRAIN, begin: (t, way), pieces: HashMap::new(), next: None }
    }

    fn world(&self, at: Vec3) -> DVec3 {
        at.as_dvec3() + self.zero()
    }

    fn zero(&self) -> DVec3 {
        DVec3::new(self.origin.x, 0.0, self.origin.y)
    }

    fn local(&self, world: DVec3) -> Vec3 {
        (world - self.zero()).as_vec3()
    }

    /// How far along the boards a place is, m, and which way `heading` goes
    /// there: 1 southwards.
    pub fn course(&self, at: Vec3, heading: Vec3) -> (f64, f64) {
        let w = self.way;
        let (t, _) = locate(w, self.world(at));
        (w.along(t), if heading.dot(w.forward(t).as_vec3()) < 0.0 { -1.0 } else { 1.0 })
    }

    /// Which slip road a place is on, how far past its nose, and how far
    /// aside of its middle.
    pub fn slip(&self, at: Vec3) -> Option<(usize, f64, f64)> {
        let world = self.world(at);
        let on = |y: f64, aside: f64| aside.abs() < if y > OPEN { 7.0 } else if y > 0.0 { Horn::half(y) + 1.0 } else { 2.0 };
        let all = self.way.horns.iter().enumerate().filter_map(|(n, h)| h.find(self.way, world).map(|(y, aside)| (n, y, aside)));
        all.filter(|f| on(f.1, f.2)).min_by(|a, b| a.2.abs().total_cmp(&b.2.abs()))
    }

    /// The slip road a place is on for good, or as good as.
    pub fn leaving(&self, at: Vec3) -> Option<usize> {
        self.slip(at).filter(|(n, y, _)| *y > if self.way.horns[*n].exit { -30.0 } else { 12.0 }).map(|s| s.0)
    }

    /// Which of [`route::ways`] this is.
    pub fn index(&self) -> usize {
        route::named(&self.way.key)
    }

    /// Where one is on the map of roads: on which way, going which way, at
    /// which `t`; on a slip road already where that leads to.
    pub fn place(&self, at: Vec3, heading: Vec3) -> navi::Place {
        if let Some(n) = self.leaving(at) {
            let horn = &self.way.horns[n];
            let (way, horn) = if horn.exit { (horn.pair.0, &route::ways()[horn.pair.0].horns[horn.pair.1]) } else { (self.index(), horn) };
            return navi::Place { way, side: horn.side, t: horn.nose };
        }
        let (t, _) = locate(self.way, self.world(at));
        navi::Place { way: self.index(), side: if heading.dot(self.way.forward(t).as_vec3()) < 0.0 { -1.0 } else { 1.0 }, t }
    }

    /// How fast to be at most because of a slip road, m/s: on it, or before
    /// one, if that is the one to take.
    pub fn calm(&self, at: Vec3, take: Option<usize>, ease: f64) -> Option<f32> {
        let calm = CALM as f64 / 3.6;
        let before = |far: f64| (calm * calm + 2.0 * ease * far.max(0.0)).sqrt() as f32;
        if let Some((n, y, _)) = self.slip(at) {
            let exit = self.way.horns[n].exit;
            if y > 0.0 || exit {
                return Some(before(if exit { -y } else { 0.0 }));
            }
        }
        let horn = &self.way.horns[take?];
        let left = (horn.nose - -self.world(at).z) * horn.out;
        (left > 0.0).then(|| before(left))
    }

    /// The tunnel close by, if there is one: where it is dry in the rain.
    pub fn roof(&self, near: Vec3) -> Option<Roof> {
        let w = self.way;
        let t = -self.world(near).z;
        let bend = w.horns_by(t).map(|h| (h, (h.bend().0 - self.world(near)).with_y(0.0).length())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|b| b.1 < 330.0);
        if let Some((horn, _)) = bend {
            let (middle, ahead, away) = horn.bend();
            return Some(Roof::Bend { middle: self.local(middle), ahead: ahead.as_vec3(), away: away.as_vec3() });
        }
        let tunnel = self.way.tunnels.iter().find(|tunnel| (t - tunnel.middle).abs() < tunnel.long as f64 * PIECE / 2.0 + 200.0)?;
        let half = tunnel.long as f64 * PIECE / 2.0;
        Some(Roof::Straight([(tunnel.middle - half, 1.0), (tunnel.middle + half, -1.0)].map(|(t, way)| (self.local(on_road(w, t, 0.0)), w.forward(t).as_vec3() * way))))
    }
}

pub enum Roof {
    /// A tunnel's two mouths, and the way in from each.
    Straight([(Vec3, Vec3); 2]),
    /// A slip road's covered bend: its circle's middle, the way in, and the
    /// way it bends.
    Bend { middle: Vec3, ahead: Vec3, away: Vec3 },
}

impl Roof {
    pub fn covers(&self, at: Vec3) -> bool {
        match self {
            Roof::Straight(mouths) => mouths.iter().all(|(mouth, inward)| (at - mouth).dot(*inward) > 0.0 && at.y < mouth.y + 12.0),
            Roof::Bend { middle, ahead, away } => {
                let v = at - middle;
                let round = v.dot(*ahead).atan2(-v.dot(*away));
                (0.0..(ROOFED / TIGHT) as f32).contains(&round) && (v.with_y(0.0).length() - TIGHT as f32).abs() < WIDE && v.y < 5.6
            }
        }
    }
}

/// On the hard shoulder where the drive begins.
pub fn start(world: &World) -> Transform {
    let fresh = Road::default();
    let road = world.get_resource::<Road>().unwrap_or(&fresh);
    let (t, way) = road.begin;
    pose(road, t, way * SHOULDER, way)
}

/// On the hard shoulder beside where the car is.
pub fn lay_by(world: &World, car: Entity) -> Transform {
    let (Some(road), Some(at)) = (world.get_resource::<Road>(), world.get::<Position>(car)) else { return start(world) };
    beside(road, at.0)
}

/// The hard shoulder beside a place; or on a slip road its middle.
fn beside(road: &Road, at: Vec3) -> Transform {
    if let Some((n, y, _)) = road.slip(at)
        && y > 0.0
    {
        let horn = &road.way.horns[n];
        let (at, out) = horn.at(road.way, y);
        let ahead = if horn.exit { out } else { -out };
        return Transform::from_translation(road.local(at) + Vec3::Y * 0.7).looking_to(ahead.as_vec3(), Vec3::Y);
    }
    let (t, u) = locate(road.way, road.world(at));
    let way = if u < 0.0 { -1.0 } else { 1.0 };
    pose(road, t, way * SHOULDER, way)
}

fn pose(road: &Road, t: f64, u: f32, way: f32) -> Transform {
    let w = road.way;
    let at = road.local(on_road(w, t, u)) + Vec3::Y * 0.7;
    Transform::from_translation(at).looking_to(w.forward(t).as_vec3() * way, Vec3::Y)
}

/// A piece of road worked out: shapes and colliders, from its anchor.
struct Plan {
    anchor: DVec3,
    /// In a tunnel, where no rain gets.
    dry: bool,
    asphalt: Shape,
    /// The slip roads' under their roofs.
    covered: Shape,
    paint: Shape,
    land: Shape,
    things: Shape,
    /// Shines by itself.
    lamps: Shape,
    /// Shines by night: windows, and red lights on what is high.
    windows: Shape,
    water: Shape,
    trees: Growth,
    turbines: Vec<(Vec3, Quat)>,
    solid: Collider,
    rails: Collider,
    ground: Collider,
    trunks: Vec<(Vec3, Quat, Collider)>,
}

/// Works out piece `k` of a way. Depends on nothing else.
fn plan(w: &Way, k: i64) -> Plan {
    let from = k as f64 * PIECE;
    // On a grid the grass repeats on.
    let anchor = DVec3::new((w.aside(from + PIECE / 2.0) / 8.0).round() * 8.0, 0.0, -from);
    let local = |p: DVec3| (p - anchor).as_vec3();
    let road = |t: f64, u: f32, lift: f32| local(on_road(w, t, u)) + Vec3::Y * lift;
    let r = |n: i32| hash(n, k as i32, 501);

    // Asphalt, with the wheels' dark tracks in the lanes.
    const ROWS: usize = 32;
    let at = |row: usize| from + PIECE * row as f64 / ROWS as f64;
    let mut asphalt = Shape::default();
    let across: Vec<f32> = (0..=40).map(|c| (c as f32 / 40.0 - 0.5) * 2.0 * EDGE).collect();
    let rows: Vec<_> = (0..=ROWS)
        .map(|row| {
            let t = at(row);
            across
                .iter()
                .map(|&u| {
                    let patch = 0.90 + 0.22 * (fbm(u * 0.2, (t * 0.03) as f32, 0, 3, 61) - 0.5);
                    let worn = LANES.iter().map(|l| (-(((u.abs() - l).abs() - 0.8) / 0.5).powi(2)).exp()).fold(0.0, f32::max);
                    let shade = patch * (1.0 - 0.16 * worn) * if u.abs() > LINES[1] { 1.10 } else { 1.0 };
                    (road(t, u, 0.0), Vec3::splat(shade), Vec2::new(u / 5.0, 52.0 * row as f32 / ROWS as f32))
                })
                .collect()
        })
        .collect();
    asphalt.ribbon(&rows, false);

    let mut paint = Shape::default();
    let white = srgb(0.93, 0.93, 0.90);
    let mut stripe = |t0: f64, t1: f64, u: f32, wide: f32| {
        let steps = ((t1 - t0) / 8.0).ceil().max(1.0) as usize;
        let rows: Vec<_> = (0..=steps)
            .map(|i| {
                let t = t0 + (t1 - t0) * i as f64 / steps as f64;
                let v = ((t - from) / 2.0) as f32;
                vec![(road(t, u - wide / 2.0, 0.014), white, Vec2::new(0.0, v)), (road(t, u + wide / 2.0, 0.014), white, Vec2::new(wide, v))]
            })
            .collect();
        paint.ribbon(&rows, false);
    };
    for side in [-1.0f32, 1.0] {
        stripe(from, from + PIECE, side * LINES[0], 0.30);
        // Beside a slip road's lane the line is broken.
        for i in 0..ROWS {
            let t = at(i);
            if !w.lane_beside(t + 4.0, side) {
                stripe(t, t + 8.0, side * LINES[1], 0.30);
            } else if i % 2 == 0 {
                stripe(t, t + 8.0, side * LINES[1], 0.30);
            }
        }
        for u in DASHES {
            for d in 0..16 {
                let t = from + 16.0 * d as f64;
                stripe(t, t + 5.5, side * u, 0.15);
            }
        }
    }

    // The land, in rows of ever wider cells to both sides.
    const FIELDS: usize = 16;
    const COLUMNS: [f32; 29] = [
        0.0, 9.0, 15.6, 17.5, 20.0, 23.5, 28.0, 36.0, 50.0, 66.0, 84.0, 105.0, 128.0, 152.0, 180.0, 215.0, 255.0, 310.0, 380.0, 460.0, 560.0, 680.0, 820.0, 1000.0, 1220.0, 1500.0, 2200.0, 3200.0, 4800.0,
    ];
    /// So many of them can be driven on.
    const NEAR: u32 = 20;
    let mut solid_land: Vec<[u32; 3]> = Vec::new();
    let over = w.underground(k);
    let land = |t: f64, u: f32| ground(w, t, u, over);
    let mut fields = Shape::default();
    for side in [-1.0f32, 1.0] {
        let first = fields.positions.len() as u32;
        for row in 0..=FIELDS {
            let t = from + PIECE * row as f64 / FIELDS as f64;
            let c = lie(w, t);
            for u in COLUMNS {
                let (x, y) = land(t, side * u);
                // The slope, from neighbours: the same seen from either piece.
                let along = land(t + 8.0, side * u);
                let back = land(t - 8.0, side * u);
                let next = land(t, side * (u + (0.1 * u).max(1.0)));
                let e = Vec3::new((along.0 - back.0) as f32, along.1 - back.1, -16.0);
                let f = Vec3::new((next.0 - x) as f32, next.1 - y, 0.0);
                let normal = (f.cross(e) * side).normalize_or(Vec3::Y);
                let p = Vec2::new(x as f32, -t as f32);
                let color = soil(&c, p, u);
                let q = local(DVec3::new(x, y as f64, -t));
                fields.vertex(q, normal, color, q.xz() / 8.0);
            }
        }
        let w = COLUMNS.len() as u32;
        for row in 0..FIELDS as u32 {
            for c in 0..w - 1 {
                let i = first + row * w + c;
                let j = i + w;
                let quad = [[i, i + 1, j], [i + 1, j + 1, j]];
                for [x, y, z] in quad {
                    let face = if side > 0.0 { [x, y, z] } else { [x, z, y] };
                    fields.indices.extend(face);
                    if c < NEAR {
                        solid_land.push(face);
                    }
                }
            }
        }
    }

    // The barrier in the middle and the rails outside. Their colliders
    // reach past the piece and bend away, so that nothing catches on ends.
    let mut things = Shape::default();
    let (concrete, steel) = (srgb(0.70, 0.69, 0.66), srgb(0.62, 0.65, 0.68));
    let (mut corners, mut faces) = (Vec::new(), Vec::new());
    for side in [-1.0f32, 1.0] {
        let profile = [(0.33, 0.0), (0.28, 0.12), (0.14, 0.42), (0.10, 0.95), (0.0, 0.95)];
        for pair in profile.windows(2) {
            let rows: Vec<_> = (0..=ROWS)
                .map(|row| {
                    let p = |(u, y): (f32, f32)| (road(at(row), side * u, y), concrete * if y < 0.3 { 0.8 } else { 1.0 }, Vec2::ZERO);
                    if side > 0.0 { vec![p(pair[1]), p(pair[0])] } else { vec![p(pair[0]), p(pair[1])] }
                })
                .collect();
            things.ribbon(&rows, false);
        }
        // The rail: a pressed beam on posts.
        let beam = [(0.0, 0.48), (0.05, 0.54), (0.05, 0.60), (0.0, 0.66), (0.05, 0.72), (0.05, 0.78), (0.0, 0.84)];
        // Between which rows there is a rail.
        let closed: Vec<bool> = (0..ROWS).map(|row| !w.open_beside(at(row) + 4.0, side)).collect();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for row in (0..ROWS).filter(|r| closed[*r]) {
            match runs.last_mut().filter(|run| run.1 == row) {
                Some(run) => run.1 += 1,
                None => runs.push((row, row + 1)),
            }
        }
        for (&(a, b), pair) in runs.iter().flat_map(|run| beam.windows(2).map(move |pair| (run, pair))) {
            for back in [false, true] {
                let rows: Vec<_> = (a..=b)
                    .map(|row| {
                        let p = |(u, y): (f32, f32)| (road(at(row), side * (RAIL + u + if back { 0.02 } else { 0.0 }), y - 0.1), steel * (0.75 + 4.0 * u), Vec2::ZERO);
                        if (side > 0.0) != back { vec![p(pair[0]), p(pair[1])] } else { vec![p(pair[1]), p(pair[0])] }
                    })
                    .collect();
                things.ribbon(&rows, false);
            }
        }
        for post in 0..64 {
            if !closed[post / 2] {
                continue;
            }
            let t = from + 4.0 * post as f64;
            let turn = Transform::default().looking_to(w.forward(t).as_vec3(), Vec3::Y).rotation;
            things.cuboid(Transform::from_translation(road(t, side * (RAIL + 0.12), 0.1)).with_rotation(turn), Vec3::new(0.10, 1.2, 0.12), steel * 0.7);
        }
        // Delineators: white, a slanted black band, a reflector.
        for post in 0..if over || w.on_bridge(k) { 0 } else { 5 } {
            let t = from + PIECE * (post as f64 + 0.5) / 5.0;
            if w.slip(t, side * 18.1) < 6.0 {
                continue;
            }
            let turn = Transform::default().looking_to(w.forward(t).as_vec3() * side, Vec3::Y).rotation;
            let at = Transform::from_translation(road(t, side * 18.1, -0.3)).with_rotation(turn);
            things.cuboid(at * Transform::from_xyz(0.0, 0.55, 0.0), Vec3::new(0.13, 1.1, 0.10), white);
            things.cuboid(at * Transform::from_xyz(0.0, 0.95, 0.0), Vec3::new(0.135, 0.22, 0.105), srgb(0.05, 0.05, 0.05));
            things.cuboid(at * Transform::from_xyz(0.0, 0.95, 0.0), Vec3::new(0.05, 0.17, 0.12), srgb(1.0, 0.75, 0.2) * 1.6);
        }
        // Which side of it the road is on, where it stands, how high it is.
        for (u, high, toward, (begin, till)) in [(side * 0.33, 1.0, side, (0, ROWS))].into_iter().chain(runs.iter().map(|run| (side * RAIL, 0.9, -side, *run))) {
            let first = corners.len() as u32;
            let last = (till - begin) as i32 + 1;
            for row in -1..=last {
                let end = row == -1 || row == last;
                let t = match row {
                    -1 => at(begin) - 2.0,
                    r if r == last => at(till) + 2.0,
                    r => at(begin + r as usize),
                };
                let u = u - if end { toward * 0.25 } else { 0.0 };
                corners.extend([road(t, u, -0.6), road(t, u, high)]);
            }
            for i in 0..(last + 1) as u32 {
                let (a, b) = (first + 2 * i, first + 2 * i + 2);
                let quad = [[a, a + 1, b], [b, a + 1, b + 1]];
                // Facing the road.
                faces.extend(if toward > 0.0 { quad.map(|[x, y, z]| [x, z, y]) } else { quad });
            }
        }
    }

    let here = lie(w, from + PIECE / 2.0);
    let (mut lamps, mut water) = (Shape::default(), Shape::default());
    if over {
        tunnel(w, k, from, &road, &mut things, &mut lamps);
    } else {
        furnish(w, k, from, &here, &road, &r, &mut things);
    }
    bridge(w, k, from, &road, &mut things);
    // Slip roads belong to the piece they leave the road in.
    let mut covered = Shape::default();
    // What is driven on: the two edges are enough, it is level across.
    let mut deck: slips::Faces = (
        (0..=ROWS).flat_map(|row| [road(at(row), -EDGE - 1.0, 0.0), road(at(row), EDGE + 1.0, 0.0)]).collect(),
        (0..ROWS as u32).flat_map(|i| [[2 * i, 2 * i + 1, 2 * i + 2], [2 * i + 1, 2 * i + 3, 2 * i + 2]]).collect(),
    );
    let mut held = (corners, faces);
    for horn in w.horns.iter().filter(|h| (from..from + PIECE).contains(&h.nose)) {
        slips::build(w, horn, &local, slips::Into { asphalt: &mut asphalt, covered: &mut covered, paint: &mut paint, things: &mut things, lamps: &mut lamps, deck: &mut deck, rails: &mut held });
    }
    let (corners, faces) = held;
    slips::signs(w, from, from + PIECE, &road, &mut things);
    waters(w, from, &local, &mut water, &mut things);
    for sight in &w.sights {
        let t = sight.t;
        if (from..from + PIECE).contains(&t) {
            let (x, y) = land(t, sight.aside);
            let to_road = Transform::default().looking_to(w.forward(t).cross(DVec3::Y).as_vec3() * -sight.aside.signum(), Vec3::Y).rotation;
            sight.build(&mut things, Transform::from_translation(local(DVec3::new(x, y as f64, -t))).with_rotation(to_road), k as u32);
        }
    }

    // Woods and single trees, by cells of the world: near ones close
    // together, far ones loosely.
    let mut trees = Growth::default();
    let mut trunks = Vec::new();
    for (side, low, high, near) in [(13.0f64, 25.0f32, 230.0f32, true), (34.0, 230.0, 1300.0, false)] {
        let (j0, j1) = ((from / side).ceil() as i64, ((from + PIECE) / side).ceil() as i64);
        for j in j0..j1 {
            let middle = w.aside(j as f64 * side);
            let reach = high as f64 * 1.2;
            let c = lie(w, j as f64 * side);
            for i in ((middle - reach) / side) as i64..((middle + reach) / side) as i64 {
                let (a, b) = (i as i32, j as i32);
                let r = |n: u32| hash(a, b, 700 + n + 50 * near as u32);
                let (x, t) = ((i as f64 + 0.8 * r(0) as f64) * side, (j as f64 + 0.8 * r(1) as f64) * side);
                let p = Vec2::new(x as f32, -t as f32);
                if r(2) > if scenery::wood(p) > c.wood { 0.85 } else { 0.03 } {
                    continue;
                }
                let u = ((x - w.aside(t)) / (1.0 + w.slant(t).powi(2)).sqrt()) as f32;
                if !(low..high).contains(&u.abs()) || clearing(w, k, t, u, &here) {
                    continue;
                }
                let at = local(DVec3::new(x, land(t, u).1 as f64 - 0.1, -t));
                let fir = 0.5 + 1.6 * (noise(p.x / 120.0, p.y / 120.0, 0, 55) - 0.5) + 0.3 * (r(3) - 0.5) < c.fir;
                let tall = if fir { 9.0 + 9.0 * r(4) } else { 8.0 + 6.5 * r(4) };
                trees::tree(&mut trees, at, tall, fir, (hash(a, b, 777) * 60_000.0) as u32, u.abs() < 36.0, 2);
                if u.abs() < 90.0 {
                    trunks.push((at + Vec3::Y * 1.5, Quat::IDENTITY, Collider::cylinder(0.32, 4.0)));
                }
            }
        }
    }
    farm(w, k, from, &here, &local, &mut things, &mut trees);

    let mut turbines = Vec::new();
    if k.rem_euclid(5) == 2 && r(25) < here.turbines {
        for n in 0..3 {
            let u = (420.0 + 260.0 * r(20 + n)) * if r(23) > 0.5 { 1.0 } else { -1.0 };
            let t = from + PIECE * (n as f64 + 0.5) / 3.0;
            if w.wet(t, u) {
                continue;
            }
            let (x, y) = land(t, u);
            let foot = local(DVec3::new(x, y as f64 - 2.0, -t));
            let turn = Quat::from_rotation_y(0.5 + 0.2 * r(24));
            landmarks::tower(&mut things, foot, turn);
            things.lamp(Transform::from_translation(foot + Vec3::Y * 76.6), Vec3::splat(1.1), RED);
            turbines.push((foot + landmarks::hub(turn), turn * Quat::from_rotation_z(n as f32)));
        }
    }

    // Behind some of the windows somebody is up.
    let mut windows = Shape::default();
    for (n, pane) in things.panes.drain(..).enumerate() {
        let r = |s: u32| hash(n as i32, k as i32, 530 + s);
        let color = match pane.lamp {
            Some(color) => color,
            None if r(0) < 0.42 => Vec3::new(1.0, 0.62 + 0.22 * r(1), 0.26 + 0.40 * r(1) * r(1)) * (0.35 + 0.75 * r(2)),
            None => continue,
        };
        windows.cuboid(pane.at, pane.size, color);
    }

    let points = |shape: &Shape| shape.positions.iter().map(|p| Vec3::from_array(*p)).collect::<Vec<_>>();
    Plan {
        anchor,
        solid: Collider::trimesh(deck.0, deck.1),
        rails: Collider::trimesh_with_config(corners, faces, TrimeshFlags::FIX_INTERNAL_EDGES),
        ground: Collider::trimesh(points(&fields), solid_land),
        dry: over,
        asphalt,
        covered,
        paint,
        land: fields,
        things,
        lamps,
        windows,
        water,
        trees,
        turbines,
        trunks,
    }
}

/// The colour of the ground: woods, fields, heath, or grass.
fn soil(c: &Country, p: Vec2, u: f32) -> Vec3 {
    let grass = c.dry.lerp(c.green, smoothstep(0.25, 0.65, scenery::lush(p)));
    let (a, b, edge) = scenery::plot(p);
    let much = c.fields * smoothstep(20.0, 34.0, u) * (1.0 - smoothstep(1500.0, 2600.0, u)) * smoothstep(0.0, 0.03, edge);
    // Pasture stays grass; between vines the earth shows.
    let crop = match c.growing(b) {
        Growing::Corn => c.crop(a, b),
        Growing::Vines => srgb(0.50, 0.47, 0.30),
        Growing::Fruit | Growing::Cows => c.green * (0.95 + 0.2 * a),
    };
    let heath = c.heather * smoothstep(0.42, 0.56, noise(p.x / 47.0, p.y / 47.0, 0, 88)) * smoothstep(19.0, 26.0, u);
    let bloom = srgb(0.56, 0.33, 0.52).lerp(srgb(0.44, 0.28, 0.36), noise(p.x / 9.0, p.y / 9.0, 0, 89));
    let shade = smoothstep(c.wood - 0.03, c.wood + 0.06, scenery::wood(p)) * smoothstep(24.0, 40.0, u);
    grass.lerp(bloom, 0.85 * heath).lerp(crop, much).lerp(c.dark, 0.85 * shade)
}

/// What stands on the fields near the road: hedges, vines, fruit trees,
/// cows, bales.
fn farm(w: &Way, k: i64, from: f64, c: &Country, local: &dyn Fn(DVec3) -> Vec3, things: &mut Shape, trees: &mut Growth) {
    const SIDE: f64 = 7.0;
    // Where a point of the land's grid is, and what grows there.
    let find = |i: i64, j: i64, dx: f64, dz: f64| {
        let (x, t) = ((i as f64 + dx) * SIDE, (j as f64 + dz) * SIDE);
        let u = ((x - w.aside(t)) / (1.0 + w.slant(t).powi(2)).sqrt()) as f32;
        (x, t, u)
    };
    let place = |x: f64, t: f64, u: f32| local(DVec3::new(x, land(w, t, u).1 as f64, -t));
    let (j0, j1) = ((from / SIDE).ceil() as i64, ((from + PIECE) / SIDE).ceil() as i64);
    for j in j0..j1 {
        let middle = w.aside(j as f64 * SIDE);
        for i in ((middle - 330.0) / SIDE) as i64..((middle + 330.0) / SIDE) as i64 {
            let r = |n: u32| hash(i as i32, j as i32, 900 + n);
            let (x, t, u) = find(i, j, 0.0, 0.0);
            if !(30.0..260.0).contains(&u.abs()) || clearing(w, k, t, u, c) || (w.in_cutting(k) && u.abs() < 150.0) {
                continue;
            }
            let p = Vec2::new(x as f32, -t as f32);
            if scenery::wood(p) > c.wood {
                continue;
            }
            let (a, b, edge) = scenery::plot(p);
            let seed = (r(9) * 60_000.0) as u32;
            if edge < 0.045 {
                if r(0) < 0.85 * c.hedges {
                    let (x, t, u) = find(i, j, 0.5 * r(1) as f64, 0.5 * r(2) as f64);
                    let tall = if r(3) > 0.93 { 9.0 } else { 3.0 + 2.2 * r(4) };
                    trees::tree(trees, place(x, t, u) - Vec3::Y * 0.3 * tall, tall * 1.3, false, seed, false, 2);
                }
                continue;
            }
            if r(5) > c.fields + 0.15 {
                continue;
            }
            match c.growing(b) {
                // Three rows of vines to a cell, across to the road.
                Growing::Vines if u.abs() < 190.0 => {
                    for row in 0..3 {
                        let dz = row as f64 / 3.0;
                        let (a, b) = (find(i, j, 0.0, dz), find(i, j, 0.93, dz));
                        country::vine(things, place(a.0, a.1, a.2), place(b.0, b.1, b.2), 0.85 + 0.3 * r(6 + row));
                    }
                }
                Growing::Fruit => trees::tree(trees, place(x, t, u) - Vec3::Y * 0.8, 5.0 + r(6), false, seed, false, 2),
                Growing::Cows if r(6) < 0.05 && u.abs() < 150.0 => {
                    let (x, t, u) = find(i, j, r(7) as f64, r(8) as f64);
                    country::cow(things, Transform::from_translation(place(x, t, u)).with_rotation(country::any(r(1))), seed);
                }
                Growing::Corn if r(6) < 0.03 && b > 0.55 && c.crop(a, b).z > 0.04 && u.abs() < 150.0 => country::bale(things, place(x, t, u), 3.0 * b),
                _ => {}
            }
        }
    }
}

/// Where a power line's pylon of piece `k` stands, if a line runs there: in
/// the world, and how it is turned.
fn pylon(w: &Way, k: i64) -> Option<(DVec3, Quat)> {
    if w.underground(k) || w.at_junction(k) || w.lake((k as f64 + 0.5) * PIECE, -1000.0) > 0.0 {
        return None;
    }
    let line = k.div_euclid(26);
    if hash(line as i32, 0, 505) > 0.6 || lie(w, k as f64 * PIECE).town > 0.6 {
        return None;
    }
    let u = (130.0 + 90.0 * hash(line as i32, 1, 505)) * if hash(line as i32, 2, 505) > 0.5 { 1.0 } else { -1.0 };
    let t = (k as f64 + 0.5) * PIECE;
    let (x, y) = land(w, t, u);
    Some((DVec3::new(x, y as f64, -t), Transform::default().looking_to(w.forward(t).as_vec3(), Vec3::Y).rotation))
}

/// Where a village stands: which side, if any.
fn village(w: &Way, k: i64, c: &Country) -> Option<f32> {
    (k.rem_euclid(5) == 3 && !w.on_bridge(k) && !w.underground(k) && hash(3, k as i32, 502) < c.villages).then(|| if hash(1, k as i32, 502) > 0.5 { 1.0 } else { -1.0 })
}

/// Whether another road crosses over in this piece.
fn overpass(w: &Way, k: i64) -> bool {
    k.rem_euclid(9) == 4 && !w.at_junction(k) && !w.on_bridge(k) && !w.in_cutting(k)
}

/// Where in it.
fn crossing(k: i64) -> f64 {
    k as f64 * PIECE + 60.0 + 100.0 * hash(1, k as i32, 501) as f64
}

/// The deck of a bridge under the road, its pillars, and what it crosses on
/// a sign.
fn bridge(w: &Way, k: i64, from: f64, road: &dyn Fn(f64, f32, f32) -> Vec3, things: &mut Shape) {
    let (concrete, steel, blue, white) = (srgb(0.68, 0.67, 0.64), srgb(0.50, 0.53, 0.56), srgb(0.02, 0.16, 0.52), srgb(0.93, 0.93, 0.91));
    for span in &w.bridges {
        let middle = span.middle;
        for way in [1.0f32, -1.0] {
            let t = middle - way as f64 * (span.half + 45.0);
            if (from..from + PIECE).contains(&t) {
                let at = Transform::from_translation(road(t, way * 21.0, 0.0)).with_rotation(Transform::default().looking_to(w.forward(t).as_vec3() * way, Vec3::Y).rotation);
                let wide = letters::width(&span.name, 0.7) + 1.0;
                things.cuboid(at * Transform::from_xyz(0.0, 1.0, -0.1), Vec3::new(0.14, 4.4, 0.14), steel);
                things.cuboid(at * Transform::from_xyz(0.0, 3.0, -0.02), Vec3::new(wide, 1.3, 0.08), blue);
                things.back(at * Transform::from_xyz(0.0, 3.0, 0.0), wide, 1.3, 0.07);
                things.text(at * Transform::from_xyz(0.0, 3.0, 0.035), &span.name, 0.7, white);
            }
        }
        if !w.on_bridge(k) || (from + PIECE / 2.0 - middle).abs() > span.half + PIECE / 2.0 {
            continue;
        }
        const STEPS: usize = 32;
        let at = |i: usize| from + PIECE * i as f64 / STEPS as f64;
        // The outline of the deck from the asphalt's right edge under it and
        // up to its left edge.
        let outline = [(15.9, -0.02), (17.5, -0.02), (17.5, -1.1), (11.0, -2.0), (9.5, -4.2), (-9.5, -4.2), (-11.0, -2.0), (-17.5, -1.1), (-17.5, -0.02), (-15.9, -0.02)];
        for (n, pair) in outline.windows(2).enumerate() {
            let color = concrete * [1.0, 0.95, 0.6, 0.75, 0.5, 0.75, 0.6, 0.95, 1.0][n];
            let rows: Vec<_> = (0..=STEPS).filter(|i| (at(*i) - middle).abs() <= span.half + 8.0).map(|i| vec![(road(at(i), pair[1].0, pair[1].1), color, Vec2::ZERO), (road(at(i), pair[0].0, pair[0].1), color, Vec2::ZERO)]).collect();
            if rows.len() > 1 {
                things.ribbon(&rows, false);
            }
        }
        // Pillars every 64 m, from the ground up.
        for n in 0..4 {
            let t = from + 64.0 * n as f64 + 32.0;
            let deep = (w.height(t) - land(w, t, 0.0).1 as f64) as f32;
            if (t - middle).abs() > span.half || deep < 6.0 {
                continue;
            }
            let turn = Transform::default().looking_to(w.forward(t).as_vec3(), Vec3::Y).rotation;
            for u in [-6.5f32, 6.5] {
                things.cuboid(Transform::from_translation(road(t, u, -2.2 - deep / 2.0)).with_rotation(turn), Vec3::new(4.4, deep + 1.0, 2.6), concrete * 0.92);
            }
        }
    }
}

/// Rivers under the bridges, and the lake with its boats.
fn waters(w: &Way, from: f64, local: &dyn Fn(DVec3) -> Vec3, water: &mut Shape, things: &mut Shape) {
    let mut sheet = |t0: f64, t1: f64, u: &[f32], level: f64| {
        let rows: Vec<Vec<_>> = [t0, t1]
            .iter()
            .map(|t| u.iter().map(|u| (local(DVec3::new(w.aside(*t) + *u as f64 * (1.0 + w.slant(*t).powi(2)).sqrt(), level, -t)), Vec3::ONE, Vec2::ZERO)).collect())
            .collect();
        water.ribbon(&rows, false);
    };
    for span in &w.bridges {
        let (reach, middle) = (span.water + 26.0, span.middle);
        let (a, b) = ((middle - reach).max(from), (middle + reach).min(from + PIECE));
        if a < b {
            sheet(a, b, &[-4800.0, -1500.0, -400.0, 0.0, 400.0, 1500.0, 4800.0], w.river(span));
        }
    }
    if w.lake(from, -1000.0) + w.lake(from + PIECE, -1000.0) > 0.0 {
        for i in 0..4 {
            sheet(from + 64.0 * i as f64, from + 64.0 * (i + 1) as f64, &[-4800.0, -2400.0, -1000.0, -300.0, -56.0], route::LAKE as f64);
        }
        for n in 0..5 {
            let r = |i: i32| hash(n, i, (from / PIECE) as i64 as u32);
            let (t, u) = (from + PIECE * r(0) as f64, -190.0 - 900.0 * r(1) * r(1));
            if w.lake(t, u) > 0.9 {
                let at = local(DVec3::new(w.aside(t) + u as f64, route::LAKE as f64, -t));
                sights::boat(things, Transform::from_translation(at).with_rotation(Quat::from_rotation_y(r(2) * TAU) * Quat::from_rotation_z(0.12)), (r(3) * 9999.0) as u32);
            }
        }
    }
}

/// A tunnel's tubes, their lights, and the walls round its mouths.
fn tunnel(w: &Way, k: i64, from: f64, road: &dyn Fn(f64, f32, f32) -> Vec3, things: &mut Shape, lamps: &mut Shape) {
    const HIGH: f32 = 6.8;
    const WALL: f32 = 17.3;
    let (concrete, tile, dark) = (srgb(0.50, 0.49, 0.46), srgb(0.80, 0.80, 0.74), srgb(0.34, 0.34, 0.33));
    let turn = |t: f64| Transform::default().looking_to(w.forward(t).as_vec3(), Vec3::Y).rotation;
    for i in 0..32 {
        let t = from + 8.0 * i as f64 + 4.0;
        let (at, turn) = (|u: f32, y: f32| Transform::from_translation(road(t, u, y)), turn(t));
        let mut put = |u: f32, y: f32, size: Vec3, color: Vec3| things.cuboid(at(u, y).with_rotation(turn), size, color);
        for side in [-1.0f32, 1.0] {
            put(side * (WALL + 0.3), 1.4, Vec3::new(0.6, 3.6, 8.3), tile);
            put(side * (WALL + 0.3), 5.0, Vec3::new(0.6, 3.6, 8.3), dark);
            // Doors out.
            if i % 16 == 8 {
                put(side * WALL, 1.1, Vec3::new(0.1, 2.4, 2.4), srgb(0.05, 0.42, 0.20));
            }
        }
        put(0.0, HIGH / 2.0, Vec3::new(0.20, HIGH, 8.3), tile * 0.9);
        put(0.0, HIGH + 0.4, Vec3::new(2.0 * WALL + 1.2, 0.8, 8.3), dark);
        for side in [-1.0f32, 1.0] {
            for u in [4.2, 12.4] {
                lamps.cuboid(at(side * u, HIGH - 0.12).with_rotation(turn), Vec3::new(0.45, 0.12, 3.4), Vec3::new(1.0, 0.90, 0.70) * 2.2);
            }
            if i % 16 == 8 {
                lamps.cuboid(at(side * (WALL - 0.12), 2.9).with_rotation(turn), Vec3::new(0.12, 0.6, 1.4), Vec3::new(0.05, 0.9, 0.35));
            }
        }
    }
    for tunnel in &w.tunnels {
        let first = tunnel.first();
        for (piece, end, way) in [(first, from, 1.0f32), (first + tunnel.long - 1, from + PIECE, -1.0)] {
            if piece != k {
                continue;
            }
            let base = w.height(end) as f32;
            let turn = turn(end);
            for n in -46..=46 {
                let u = n as f32 * 2.0;
                let (top, open) = (ground(w, end, u, true).1 - base + 1.0, ground(w, end, u, false).1 - base);
                let low = if u.abs() < WALL { HIGH } else { open - 1.0 };
                if top - 1.0 > open + 0.2 && top > low {
                    things.cuboid(Transform::from_translation(road(end, u, (top + low) / 2.0)).with_rotation(turn), Vec3::new(2.04, top - low, 1.0), concrete);
                }
            }
            let face = Transform::from_translation(road(end, way * 9.0, HIGH + 1.5)).with_rotation(Transform::default().looking_to(w.forward(end).as_vec3() * way, Vec3::Y).rotation);
            things.text(face * Transform::from_xyz(0.0, 0.0, 0.6), &tunnel.name, 1.0, srgb(0.95, 0.95, 0.92));
        }
    }
}

/// Nothing grows here.
fn clearing(w: &Way, k: i64, t: f64, u: f32, c: &Country) -> bool {
    let bridge = overpass(w, k) && u.abs() < 190.0 && (t - crossing(k)).abs() < 24.0;
    let sight = w.sights.iter().any(|s| (t - s.t).abs() < 120.0 && (u - s.aside).abs() < if s.hill.0 > 0.0 { 60.0 } else { 90.0 });
    // Among a city's blocks there are few trees.
    let built = c.town > 0.3 && (40.0..420.0).contains(&u.abs()) && hash((u * 3.0) as i32, k as i32, 506) < c.town;
    // A view of the lake.
    let view = (-260.0..0.0).contains(&u) && w.lake(t, -1000.0) > 0.3 && hash((t * 7.0) as i32, 5, 506) > 0.12;
    // Nor before the signs of a junction, on either side.
    let side = u.signum() as f64;
    let sign = u.abs() < 48.0 && w.junctions.iter().any(|j| (-130.0..12.0).contains(&((t - j) * side + 250.0)));
    bridge || sign || built || view || w.slip(t, u) < if u.abs() < 45.0 { 11.0 } else { 14.0 } || w.wet(t, u) || sight || village(w, k, c).is_some_and(|side| (110.0..310.0).contains(&(u * side)))
}

/// The signs about speed for those who drive `way`: at which km, and the
/// limit, or none any more.
fn limit_signs(w: &Way, way: f32) -> Vec<(f64, Option<u32>)> {
    let mut all = Vec::new();
    let mut edges: Vec<f64> = w.limits.iter().flat_map(|l| [l.0, l.1]).collect();
    edges.sort_by(f64::total_cmp);
    for (i, edge) in edges.iter().enumerate() {
        let after = w.limit(edge + 0.01 * way as f64);
        if after != w.limit(edge - 0.01 * way as f64) {
            all.push((*edge, after));
        }
        // Again every two kilometres or so, to remind them.
        if let Some(next) = edges.get(i + 1) {
            let n = ((next - edge) / 2.0) as i32;
            for k in 1..=n {
                let km = edge + (next - edge) * k as f64 / (n + 1) as f64;
                if let Some(limit) = w.limit(km) {
                    all.push((km, Some(limit)));
                }
            }
        }
    }
    all
}

/// Signs, bridges, noise walls, villages: what piece `k` has beside and
/// over it.
fn furnish(w: &Way, k: i64, from: f64, c: &Country, road: &dyn Fn(f64, f32, f32) -> Vec3, r: &dyn Fn(i32) -> f32, things: &mut Shape) {
    let (white, blue, black, steel, concrete) = (srgb(0.93, 0.93, 0.91), srgb(0.02, 0.16, 0.52), srgb(0.03, 0.03, 0.035), srgb(0.50, 0.53, 0.56), srgb(0.66, 0.65, 0.62));
    // Facing the traffic that goes `way` along the road.
    let facing = |t: f64, u: f32, y: f32, way: f32| {
        Transform::from_translation(road(t, u, y)).with_rotation(Transform::default().looking_to(w.forward(t).as_vec3() * way, Vec3::Y).rotation)
    };
    let kind = k.rem_euclid(12);
    let (over, home) = (w.in_cutting(k), "DEUTSCHLAND".to_string());
    for way in [1.0f32, -1.0] {
        // Kilometre boards, every 500 m along the road.
        let first = (w.along(from) / 500.0).ceil() as i64;
        let next = (w.along(from + PIECE) / 500.0).ceil() as i64;
        for half in first..next {
            let at = facing(w.clear_of_slips(w.at(500.0 * half as f64), way), way * 18.6, 0.0, way);
            let text = format!("{:.1}", half.abs() as f64 / 2.0);
            things.cuboid(at * Transform::from_xyz(0.0, 0.8, -0.08), Vec3::new(0.08, 2.4, 0.08), steel);
            things.cuboid(at * Transform::from_xyz(0.0, 1.9, 0.0), Vec3::new(1.5, 0.75, 0.06), blue);
            things.back(at * Transform::from_xyz(0.0, 1.9, 0.0), 1.5, 0.75, 0.035);
            things.text(at * Transform::from_xyz(0.0, 1.9, 0.04), &text, 0.42, white);
        }
        // Limits: where one begins or changes, and now and then in it; and
        // the end of them all.
        for (at, sign) in limit_signs(w, way) {
            let t = w.at(at * 1000.0);
            if !(from..from + PIECE).contains(&t) {
                continue;
            }
            for u in [way * 18.3, way * 0.01] {
                let at = facing(if u.abs() < 1.0 { t } else { w.clear_of_slips(t, way) }, u, if u.abs() < 1.0 { 0.9 } else { 0.0 }, way);
                things.cuboid(at * Transform::from_xyz(0.0, 1.5, -0.10), Vec3::new(0.09, 3.6, 0.09), steel);
                let disc = at * Transform::from_xyz(0.0, 2.7, 0.0).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
                if let Some(limit) = sign {
                    slips::disc(things, at * Transform::from_xyz(0.0, 2.7, 0.0), limit);
                    continue;
                }
                things.round(disc * Transform::from_xyz(0.0, -0.04, 0.0), 0.62, 0.62, 0.04, 32, black);
                things.round(disc * Transform::from_xyz(0.0, -0.05, 0.0), 0.62, 0.62, 0.01, 32, srgb(0.56, 0.58, 0.60));
                things.round(disc, 0.585, 0.585, 0.02, 32, white);
                for bar in 0..5 {
                    let off = (bar as f32 - 2.0) * 0.105;
                    let long = 2.0 * (0.56f32.powi(2) - off * off).sqrt();
                    let turn = Quat::from_rotation_z(-0.9);
                    let place = at * Transform::from_translation(Vec3::new(0.0, 2.7, 0.03) + turn * Vec3::X * off).with_rotation(turn);
                    things.cuboid(place, Vec3::new(0.05, long, 0.01), black);
                }
            }
        }
        // The grey box that flashes.
        for (at, whose) in w.cameras.iter().copied() {
            let t = w.at(at * 1000.0);
            if whose == way && (from..from + PIECE).contains(&t) {
                let at = facing(w.clear_of_slips(t, way), way * 17.9, 0.0, way);
                things.round(at * Transform::from_xyz(0.0, -0.8, 0.0), 0.34, 0.34, 3.4, 16, srgb(0.42, 0.45, 0.47));
                for y in [1.35, 1.9, 2.35] {
                    things.round(at * Transform::from_xyz(0.0, y, 0.0), 0.355, 0.355, 0.2, 16, black);
                }
            }
        }
        // Signs over the carriageway: the next towns and how far.
        if kind == 8 && !w.on_bridge(k) && !w.at_junction(k) {
            let t = from + 128.0;
            for u in [0.0, way * 18.4] {
                things.cuboid(facing(t, u, 4.0, way), Vec3::new(0.45, 9.0, 0.45), steel);
            }
            things.cuboid(facing(t, way * 9.2, 8.2, way), Vec3::new(18.8, 0.5, 0.4), steel);
            let here = w.along(t) / 1000.0;
            for (n, city) in w.next(here, way).into_iter().take(2).enumerate() {
                let far = (city.km - here).abs().round().max(1.0);
                let board = facing(t, way * (4.8 + 8.8 * n as f32), 7.6, way) * Transform::from_xyz(0.0, 0.0, 0.35);
                things.cuboid(board, Vec3::new(8.3, 3.0, 0.12), blue);
                things.back(board, 8.3, 3.0, 0.07);
                for (w, h, x, y) in [(8.0, 0.08, 0.0, 1.38), (8.0, 0.08, 0.0, -1.38), (0.08, 2.76, -3.98, 0.0), (0.08, 2.76, 3.98, 0.0)] {
                    things.cuboid(board * Transform::from_xyz(x, y, 0.06), Vec3::new(w, h, 0.02), white);
                }
                // Long names in smaller letters.
                let high = 0.88 * (7.7 / letters::width(&city.name, 0.88)).min(1.0);
                things.text(board * Transform::from_xyz(0.0, 0.62, 0.075), &city.name, high, white);
                things.text(board * Transform::from_xyz(0.0, -0.66, 0.075), &format!("{far} KM"), 0.80, white);
            }
        }
        // Walls against the noise, by the woods' edge.
        if !w.at_junction(k) && (((9..=11).contains(&k.rem_euclid(23)) && way > 0.0 && !w.on_bridge(k)) || (c.town > 0.5 && (k + 2 * (way > 0.0) as i64).rem_euclid(7) < 4 && !w.on_bridge(k) && !w.in_cutting(k))) {
            for n in 0..64 {
                let t = from + 4.0 * n as f64 + 2.0;
                let color = if (n / 2) % 4 == 0 { srgb(0.62, 0.66, 0.60) } else { srgb(0.30, 0.42, 0.33) };
                things.cuboid(facing(t, way * 21.0, 1.6, way), Vec3::new(0.18, 4.6, 4.02), color);
                things.cuboid(facing(t - 2.0, way * 21.0, 1.7, way), Vec3::new(0.32, 4.9, 0.25), steel);
            }
        }
    }
    // Every city has its name beside the road.
    for city in w.stops() {
        let s = city.km * 1000.0;
        if !(w.along(from)..w.along(from + PIECE)).contains(&s) {
            continue;
        }
        for way in [1.0f32, -1.0] {
            let at = facing(w.clear_of_slips(w.at(s), way), way * 21.5, 0.0, way);
            let wide = letters::width(&city.name, 1.1) + 1.4;
            for side in [-1.0f32, 1.0] {
                things.cuboid(at * Transform::from_xyz(side * wide * 0.35, 1.6, -0.12), Vec3::new(0.16, 5.0, 0.16), steel);
            }
            things.cuboid(at * Transform::from_xyz(0.0, 3.4, -0.05), Vec3::new(wide, 2.0, 0.10), steel);
            things.cuboid(at * Transform::from_xyz(0.0, 3.4, -0.01), Vec3::new(wide, 2.0, 0.10), white);
            things.cuboid(at * Transform::from_xyz(0.0, 3.4, 0.02), Vec3::new(wide - 0.14, 1.86, 0.10), blue);
            things.text(at * Transform::from_xyz(0.0, 3.4, 0.085), &city.name, 1.1, white);
        }
    }
    // Where another autobahn crosses: its name a little before, and the
    // number of this one.
    for (km, name) in &w.crossings {
        for way in [1.0f32, -1.0] {
            let s = (km - 0.25 * way as f64) * 1000.0;
            if !(w.along(from)..w.along(from + PIECE)).contains(&s) || over {
                continue;
            }
            let (number, wide) = (w.road(*km), letters::width(name, 0.72) + 3.6);
            let at = facing(w.clear_of_slips(w.at(s), way), way * (20.0 + wide / 2.0), 0.0, way);
            for side in [-1.0f32, 1.0] {
                things.cuboid(at * Transform::from_xyz(side * wide * 0.36, 1.6, -0.12), Vec3::new(0.16, 5.4, 0.16), steel);
            }
            things.cuboid(at * Transform::from_xyz(0.0, 3.6, -0.01), Vec3::new(wide, 1.9, 0.10), white);
            things.back(at * Transform::from_xyz(0.0, 3.6, 0.0), wide, 1.9, 0.07);
            things.cuboid(at * Transform::from_xyz(0.0, 3.6, 0.02), Vec3::new(wide - 0.14, 1.76, 0.10), blue);
            things.text(at * Transform::from_xyz(1.1, 3.6, 0.085), name, 0.72, white);
            // Two roads that cross.
            let mark = at * Transform::from_xyz(1.45 - wide / 2.0, 3.6, 0.08);
            for turn in [0.75f32, -0.75] {
                things.cuboid(mark * Transform::from_rotation(Quat::from_rotation_z(turn)), Vec3::new(0.20, 1.35, 0.02), white);
            }
            // Which road one is on, above it.
            let tab = letters::width(number, 0.55) + 0.6;
            things.cuboid(at * Transform::from_xyz(tab / 2.0 - wide / 2.0, 5.0, 0.0), Vec3::new(tab, 0.85, 0.10), white);
            things.back(at * Transform::from_xyz(tab / 2.0 - wide / 2.0, 5.0, 0.0), tab, 0.85, 0.06);
            things.cuboid(at * Transform::from_xyz(tab / 2.0 - wide / 2.0, 5.0, 0.03), Vec3::new(tab - 0.12, 0.73, 0.10), blue);
            things.text(at * Transform::from_xyz(tab / 2.0 - wide / 2.0, 5.0, 0.085), number, 0.55, white);
        }
    }
    // The border, or the sea: what lies beyond, twelve stars round it.
    for (km, name, way) in [(-0.35, &w.abroad.0, -1.0f32), (w.length() + 0.35, &w.abroad.1, 1.0), (0.12, &home, 1.0), (w.length() - 0.12, &home, -1.0)] {
        // Coming in, only from abroad.
        let beyond = if km < w.length() / 2.0 { &w.abroad.0 } else { &w.abroad.1 };
        let s = km * 1000.0;
        if beyond.is_empty() || !(w.along(from)..w.along(from + PIECE)).contains(&s) {
            continue;
        }
        let wide = (letters::width(name, 0.6) + 1.0).max(4.6);
        let at = facing(w.clear_of_slips(w.at(s), way), way * (19.5 + wide / 2.0), 0.0, way);
        for side in [-1.0f32, 1.0] {
            things.cuboid(at * Transform::from_xyz(side * wide * 0.36, 1.8, -0.12), Vec3::new(0.18, 6.2, 0.18), steel);
        }
        things.cuboid(at * Transform::from_xyz(0.0, 4.0, 0.0), Vec3::new(wide, 4.2, 0.10), white);
        things.back(at * Transform::from_xyz(0.0, 4.0, 0.0), wide, 4.2, 0.06);
        things.cuboid(at * Transform::from_xyz(0.0, 4.0, 0.03), Vec3::new(wide - 0.14, 4.06, 0.10), srgb(0.02, 0.12, 0.55));
        things.text(at * Transform::from_xyz(0.0, 4.0, 0.09), name, 0.6, white);
        for star in 0..12 {
            let (sin, cos) = (TAU * star as f32 / 12.0).sin_cos();
            let place = at * Transform::from_xyz(sin * (wide / 2.0 - 0.45).min(4.0), 4.0 + cos * 1.6, 0.09);
            for turn in 0..2 {
                things.cuboid(place * Transform::from_rotation(Quat::from_rotation_z(0.785 * turn as f32)), Vec3::new(0.21, 0.21, 0.01), srgb(1.0, 0.80, 0.05));
            }
        }
    }
    // The brown signs: what country this is.
    for (n, &(starts, land)) in w.lands().iter().enumerate() {
        for way in [1.0f32, -1.0] {
            // Seen on the way into it, which from the south is its far end.
            let border = if way > 0.0 { starts.max(1.0) } else { w.lands().get(n + 1).map_or(w.length() + 1.0, |r| r.0) };
            let s = (border + 0.3 * way as f64) * 1000.0;
            if !(w.along(from)..w.along(from + PIECE)).contains(&s) {
                continue;
            }
            let (brown, wide) = (srgb(0.36, 0.20, 0.10), letters::width(country::REGIONS[land].name, 0.85) + 1.6);
            let at = facing(w.clear_of_slips(w.at(s), way), way * (20.5 + wide / 2.0), 0.0, way);
            for side in [-1.0f32, 1.0] {
                things.cuboid(at * Transform::from_xyz(side * wide * 0.38, 1.6, -0.15), Vec3::new(0.18, 5.4, 0.18), steel);
            }
            things.cuboid(at * Transform::from_xyz(0.0, 3.5, -0.05), Vec3::new(wide, 2.7, 0.10), steel);
            things.cuboid(at * Transform::from_xyz(0.0, 3.5, 0.0), Vec3::new(wide, 2.7, 0.10), white);
            things.cuboid(at * Transform::from_xyz(0.0, 3.5, 0.03), Vec3::new(wide - 0.18, 2.52, 0.10), brown);
            things.text(at * Transform::from_xyz(0.0, 3.0, 0.095), country::REGIONS[land].name, 0.85, white);
            // Hills over the name, as such signs have.
            for h in 0..5 {
                let (x, high) = ((h as f32 - 2.0) * wide * 0.15, 0.25 + 0.5 * hash(h, n as i32, 507));
                things.cuboid(at * Transform::from_xyz(x, 3.85 + high / 2.0, 0.085), Vec3::new(wide * 0.16, high, 0.02), white);
            }
        }
    }
    // A city's blocks, higher the further back.
    if c.town > 0.05 {
        for n in 0..84 {
            let h = |s: u32| hash(n, k as i32, 520 + s);
            let (row, side) = (n % 7, if (n / 7) % 2 == 0 { 1.0f32 } else { -1.0 });
            let u = side * ([52.0, 84.0, 122.0, 170.0, 230.0, 300.0, 390.0][row as usize] + 10.0 * h(0));
            if h(1) > 0.8 * c.town || (overpass(w, k) && u.abs() < 90.0) || (w.in_cutting(k) && u.abs() < 140.0) || w.on_bridge(k) {
                continue;
            }
            let t = from + PIECE * ((n / 14) as f64 + 0.15 + 0.7 * h(2) as f64) / 6.0;
            if w.wet(t, u) || w.slip(t, u) < 27.0 {
                continue;
            }
            let (x, y) = land(w, t, u);
            let at = road(t, 0.0, 0.0) + Vec3::new((x - w.aside(t)) as f32, y - w.height(t) as f32, 0.0);
            let turn = Transform::default().looking_to(w.forward(t).as_vec3(), Vec3::Y).rotation;
            let high = 8.0 + 14.0 * h(3) + if h(4) > 0.86 { 8.0 * row as f32 } else { 0.0 };
            country::block(things, Transform::from_translation(at).with_rotation(turn), Vec3::new(12.0 + 8.0 * h(5), high, 14.0 + 16.0 * h(6)), c.brick, (k as u32).wrapping_mul(97).wrapping_add(9000 + n as u32));
        }
    }
    if let Some((foot, turn)) = pylon(w, k) {
        let off = |world: DVec3| road(from, 0.0, 0.0) + (world - on_road(w, from, 0.0)).as_vec3();
        country::pylon(things, off(foot), turn);
        if let Some((next, _)) = pylon(w, k + 1).filter(|_| (k + 1).rem_euclid(26) != 0) {
            country::wires(things, off(foot), off(next), turn);
        }
    }
    // A bridge across, with a van on it as often as not.
    if overpass(w, k) {
        let t = crossing(k);
        let at = facing(t, 0.0, 0.0, 1.0);
        let put = |x: f32, y: f32, z: f32| at * Transform::from_xyz(x, y, z);
        things.cuboid(put(0.0, 7.0, 0.0), Vec3::new(96.0, 1.1, 10.0), concrete);
        for side in [-1.0f32, 1.0] {
            things.cuboid(put(0.0, 8.1, side * 4.8), Vec3::new(96.0, 1.1, 0.12), srgb(0.20, 0.34, 0.52));
            for z in [-3.2, 0.0, 3.2] {
                things.round(put(side * 19.6, -2.0, z), 0.55, 0.55, 8.6, 12, concrete * 0.9);
            }
            // The bank it lands on, and the road down from there.
            const STEPS: usize = 7;
            let point = |i: usize, z: f32, foot: bool| {
                let f = i as f32 / STEPS as f32;
                let u = side * (47.0 + 125.0 * f);
                let ground = land(w, t, u).1 - w.height(t) as f32 - 0.2;
                let top = ground + (7.5 - ground) * (1.0 - smoothstep(0.0, 1.0, f)) + 0.35;
                let (y, z) = if foot { (ground - 0.6, z * (1.0 + 0.32 * (top - ground))) } else { (top, z) };
                at.transform_point(Vec3::new(u, y, z))
            };
            let green = c.green * 0.42;
            for i in 0..STEPS {
                let flip = |[a, b, c, d]: [Vec3; 4]| if side > 0.0 { [a, b, c, d] } else { [d, c, b, a] };
                things.quad(flip([point(i, 5.0, false), point(i + 1, 5.0, false), point(i + 1, -5.0, false), point(i, -5.0, false)]), srgb(0.36, 0.36, 0.37));
                things.quad(flip([point(i, 5.0, true), point(i + 1, 5.0, true), point(i + 1, 5.0, false), point(i, 5.0, false)]), green);
                things.quad(flip([point(i + 1, -5.0, true), point(i, -5.0, true), point(i, -5.0, false), point(i + 1, -5.0, false)]), green);
            }
            things.quad(
                if side > 0.0 { [point(0, -5.0, true), point(0, 5.0, true), point(0, 5.0, false), point(0, -5.0, false)] } else { [point(0, 5.0, true), point(0, -5.0, true), point(0, -5.0, false), point(0, 5.0, false)] },
                concrete * 0.85,
            );
        }
        for z in [-3.2, 0.0, 3.2] {
            things.round(put(0.0, 0.0, z), 0.5, 0.5, 6.6, 12, concrete * 0.9);
        }
        if r(2) > 0.4 {
            vehicle(things, put(-30.0 + 60.0 * r(3), 7.55, 2.2) * Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2)), Kind::Van, white);
        }
    }
    if let Some(side) = village(w, k, c) {
        for n in 0..15 {
            let (a, b) = (hash(n, k as i32, 503), hash(n, k as i32, 504));
            let (t, u) = (from + 20.0 + 215.0 * ((n % 5) as f64 + 0.6 * a as f64) / 5.0, side * (140.0 + 48.0 * (n / 5) as f32 + 18.0 * b));
            if w.wet(t, u) || w.slip(t, u) < 27.0 {
                continue;
            }
            let (x, y) = land(w, t, u);
            let at = road(t, 0.0, 0.0) + Vec3::new((x - w.aside(t)) as f32, y - w.height(t) as f32, 0.0);
            let at = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(TAU * (0.25 * (n % 4) as f32 + 0.05 * a)));
            if n == 7 {
                landmarks::church(things, at);
            } else {
                c.house(things, at, Vec3::new(9.0 + 5.0 * a, if b > 0.35 { 5.4 } else { 2.9 }, 7.5 + 1.5 * b), (k as u32).wrapping_mul(16).wrapping_add(5000 + n as u32));
            }
        }
    }
}

#[derive(Resource)]
struct Looks {
    /// Under the sky, and in a tunnel.
    asphalt: [Handle<StandardMaterial>; 2],
    paint: [Handle<StandardMaterial>; 2],
    grass: Handle<StandardMaterial>,
    plain: Handle<StandardMaterial>,
    leaves: Handle<StandardMaterial>,
    far: Handle<StandardMaterial>,
    lamps: Handle<StandardMaterial>,
    windows: Handle<StandardMaterial>,
    /// The others' lights, by kind, and their looks.
    beams: Vec<Handle<Mesh>>,
    shine: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
    rotor: Handle<Mesh>,
    cars: Vec<Handle<Mesh>>,
    lacquer: Handle<StandardMaterial>,
}

fn looks(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    let foliage = trees::foliage();
    let mut cut = |image: Image| {
        materials.add(StandardMaterial {
            base_color_texture: Some(images.add(image)),
            perceptual_roughness: 0.8,
            reflectance: 0.0,
            diffuse_transmission: 0.25,
            alpha_mode: AlphaMode::Mask(0.5),
            cull_mode: None,
            ..default()
        })
    };
    let (far, leaves) = (cut(trees::portraits(&foliage)), cut(foliage.image()));
    let cars = (0..KINDS.len() * COLORS.len())
        .map(|i| {
            let mut shape = Shape::default();
            let kind = KINDS[i / COLORS.len()];
            let (r, g, b) = COLORS[i % COLORS.len()];
            // Around its collider's middle.
            vehicle(&mut shape, Transform::from_xyz(0.0, -kind.size().y / 2.0 - CLEAR, 0.0), kind, srgb(r, g, b));
            meshes.add(shape.mesh())
        })
        .collect();
    let asphalt = StandardMaterial { base_color_texture: Some(images.add(roadside::asphalt_texture())), perceptual_roughness: 0.82, reflectance: 0.35, ..default() };
    let paint = StandardMaterial { base_color_texture: Some(images.add(roadside::paint_texture())), perceptual_roughness: 0.55, depth_bias: 20.0, ..default() };
    commands.insert_resource(Looks {
        asphalt: [asphalt.clone(), asphalt].map(|m| materials.add(m)),
        paint: [paint.clone(), paint].map(|m| materials.add(m)),
        grass: materials.add(StandardMaterial { base_color_texture: Some(images.add(scenery::grass_texture())), perceptual_roughness: 0.95, reflectance: 0.2, ..default() }),
        plain: materials.add(StandardMaterial { perceptual_roughness: 0.75, reflectance: 0.3, ..default() }),
        lamps: materials.add(StandardMaterial { unlit: true, ..default() }),
        windows: materials.add(StandardMaterial { unlit: true, ..default() }),
        beams: KINDS.map(|kind| meshes.add(headlights(kind))).to_vec(),
        shine: materials.add(StandardMaterial {
            base_color_texture: Some(images.add(particles::spot_texture())),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        }),
        water: materials.add(StandardMaterial { base_color: Color::srgb(0.10, 0.20, 0.26), perceptual_roughness: 0.16, reflectance: 0.5, ..default() }),
        lacquer: materials.add(StandardMaterial { perceptual_roughness: 0.28, reflectance: 0.5, ..default() }),
        leaves,
        far,
        rotor: meshes.add(landmarks::rotor().mesh()),
        cars,
    });
}

/// Seen only when it is dark enough for lights.
#[derive(Component)]
struct ByNight;

/// Lights go on as it gets dark, and off again.
fn lights(weather: Res<Weather>, looks: Option<Res<Looks>>, mut materials: ResMut<Assets<StandardMaterial>>, mut all: Query<&mut Visibility, With<ByNight>>, mut last: Local<f32>) {
    let Some(looks) = looks else { return };
    let dark = weather.dark();
    let on = if dark > 0.12 { Visibility::Inherited } else { Visibility::Hidden };
    for mut seen in &mut all {
        seen.set_if_neq(on);
    }
    if (dark - *last).abs() < 0.004 && !looks.is_added() {
        return;
    }
    *last = dark;
    // Nobody lights a lamp because it rains at noon; cars do.
    let evening = 1.0 - weather.daylight();
    for (look, bright) in [(&looks.windows, 0.10 + 0.75 * evening), (&looks.shine, dark * (1.0 - 0.45 * evening))] {
        if let Some(mut m) = materials.get_mut(look) {
            m.base_color = Color::linear_rgb(bright, bright, bright);
        }
    }
}

/// The glow of a car's lamps, and the light on the road before it: patches of
/// light added to the picture, around its collider's middle.
fn headlights(kind: Kind) -> Mesh {
    let mut shape = Shape::default();
    let size = kind.size();
    let road = -size.y / 2.0 - CLEAR;
    let (nose, high, wide) = (-size.z / 2.0 - 0.12, road + if kind == Kind::Truck { 0.85 } else { 0.70 }, size.x / 2.0 - 0.26);
    let mut patch = |middle: Vec3, right: Vec3, up: Vec3, color: Vec3| shape.quad([middle - right - up, middle + right - up, middle + right + up, middle - right + up], color);
    for side in [-1.0f32, 1.0] {
        for (reach, color) in [(0.95, Vec3::new(0.55, 0.52, 0.46)), (0.26, Vec3::new(7.0, 6.6, 5.8))] {
            patch(Vec3::new(side * wide, high, nose), Vec3::X * reach, Vec3::Y * reach, color);
        }
        for (reach, color) in [(0.55, Vec3::new(0.40, 0.015, 0.01)), (0.22, Vec3::new(3.0, 0.10, 0.05))] {
            patch(Vec3::new(side * wide, high + 0.1, -nose), Vec3::X * reach, Vec3::Y * reach, color);
        }
    }
    patch(Vec3::new(0.0, road + 0.07, nose - 15.0), Vec3::X * 3.4, Vec3::Z * 15.0, Vec3::new(0.115, 0.108, 0.092));
    shape.mesh()
}

/// Meshes and looks, in the game; not there without a window.
#[derive(SystemParam)]
struct Drawing<'w> {
    looks: Option<Res<'w, Looks>>,
    meshes: Option<ResMut<'w, Assets<Mesh>>>,
}

/// Puts a worked-out piece into the world.
fn lay(commands: &mut Commands, drawing: &mut Drawing, road: &Road, plan: Plan) -> Vec<Entity> {
    let at = Transform::from_translation(road.local(plan.anchor));
    let layers = CollisionLayers::new(Layer::Static, LayerMask::ALL);
    let solid = commands.spawn((Part, Name::new("Autobahn"), RigidBody::Static, plan.solid, layers, Friction::new(0.05), at)).id();
    let rails = commands.spawn((Part, Name::new("Rails"), RigidBody::Static, plan.rails, layers, Friction::new(0.05), at)).id();
    let ground = commands.spawn((Part, Name::new("Fields"), RigidBody::Static, plan.ground, layers, Meadow { paved: (Vec2::MAX, Vec2::MAX) }, at)).id();
    let mut all = vec![solid, rails, ground];
    if !plan.trunks.is_empty() {
        all.push(commands.spawn((Part, Name::new("Trunks"), RigidBody::Static, Collider::compound(plan.trunks), layers, at)).id());
    }
    if let (Some(looks), Some(meshes)) = (&drawing.looks, &mut drawing.meshes) {
        commands.entity(solid).insert(Visibility::default());
        let wet = |dry: f32, soaked: f32| (!plan.dry).then_some(Shines(dry, soaked));
        let inside = plan.dry as usize;
        for (shape, look, shiny) in [(plan.asphalt, &looks.asphalt[inside], wet(0.82, 0.18)), (plan.covered, &looks.asphalt[1], None), (plan.paint, &looks.paint[inside], wet(0.55, 0.2)), (plan.land, &looks.grass, None), (plan.lamps, &looks.lamps, None), (plan.water, &looks.water, None)] {
            if shape.is_empty() {
                continue;
            }
            let mut part = commands.spawn((Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(look.clone()), NotShadowCaster, ChildOf(solid)));
            if let Some(shiny) = shiny {
                part.insert(shiny);
            }
        }
        for (shape, look) in [(plan.things, &looks.plain), (plan.trees.solid, &looks.plain), (plan.trees.cards, &looks.leaves), (plan.trees.far, &looks.far)] {
            if !shape.is_empty() {
                commands.spawn((Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(look.clone()), ChildOf(solid)));
            }
        }
        if !plan.windows.is_empty() {
            commands.spawn((ByNight, Mesh3d(meshes.add(plan.windows.mesh())), MeshMaterial3d(looks.windows.clone()), NotShadowCaster, Visibility::Hidden, ChildOf(solid)));
        }
        for (hub, turn) in plan.turbines {
            commands.spawn((Rotor(0.9), Mesh3d(looks.rotor.clone()), MeshMaterial3d(looks.plain.clone()), Transform::from_translation(hub).with_rotation(turn), ChildOf(solid)));
        }
    }
    all
}

/// Builds pieces ahead, drops those behind.
fn stream(mut commands: Commands, road: Option<ResMut<Road>>, mut drawing: Drawing, car: Single<(&Position, &Rotation), With<Player>>) {
    let Some(mut road) = road else { return };
    let road = &mut *road;
    let w = road.way;
    let (t, _) = locate(w, road.world(car.0.0));
    let here = (t / PIECE).floor() as i64;
    let ahead = (car.1.0 * Vec3::NEG_Z).dot(w.forward(t).as_vec3()) >= 0.0;
    let (low, high) = if ahead { (here - BEHIND, here + AHEAD) } else { (here - AHEAD, here + BEHIND) };
    // Two pieces' grace, so that turning round there doesn't churn.
    road.pieces.retain(|k, piece| {
        let keep = (low - 2..=high + 2).contains(k);
        if !keep && let Piece::Here(all) = piece {
            for entity in all.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        keep
    });
    // What the car is about to stand on can't wait.
    for k in here - 1..=here + 1 {
        if !matches!(road.pieces.get(&k), Some(Piece::Here(_))) {
            let plan = match road.pieces.remove(&k) {
                Some(Piece::Building(task)) => block_on(task),
                _ => plan(w, k),
            };
            let all = lay(&mut commands, &mut drawing, road, plan);
            road.pieces.insert(k, Piece::Here(all));
        }
    }
    let mut order: Vec<i64> = (low..=high).collect();
    order.sort_by_key(|k| (k - here).abs());
    let mut busy = 0;
    // On a slip road, that to which it leads is the more urgent.
    match road.slip(car.0.0).filter(|s| s.1 > 0.0 && w.horns[s.0].exit) {
        Some((n, ..)) => {
            let (way, m) = w.horns[n].pair;
            let (to, next) = (&route::ways()[way], road.next.get_or_insert_with(|| (way, HashMap::new())));
            let horn = &to.horns[m];
            let first = (horn.nose / PIECE).floor() as i64;
            for k in [0, 1, -1, 2, 3, 4, 5].map(|n| first + n * horn.side as i64) {
                let piece = next.1.entry(k).or_insert_with(|| Piece::Building(AsyncComputeTaskPool::get().spawn(async move { plan(to, k) })));
                busy += matches!(piece, Piece::Building(task) if !task.is_finished()) as i32;
            }
        }
        None => road.next = None,
    }
    // One a frame is laid down.
    let mut laid = false;
    for k in order {
        match road.pieces.get_mut(&k) {
            Some(Piece::Here(_)) => {}
            Some(Piece::Building(task)) => {
                busy += 1;
                if !laid && let Some(plan) = block_on(poll_once(task)) {
                    laid = true;
                    let all = lay(&mut commands, &mut drawing, road, plan);
                    road.pieces.insert(k, Piece::Here(all));
                }
            }
            None if busy < 3 => {
                busy += 1;
                road.pieces.insert(k, Piece::Building(AsyncComputeTaskPool::get().spawn(async move { plan(w, k) })));
            }
            None => {}
        }
    }
}

/// Moves the world back when the car has gone far from its zero. Just
/// before a physics step: the bodies' boxes are renewed at its start, and
/// what is drawn between steps has its start moved as well.
fn recentre(world: &mut World) {
    if !world.contains_resource::<Road>() {
        return;
    }
    let Some(at) = world.query_filtered::<&Position, With<Player>>().iter(world).next().map(|p| p.0) else { return };
    if at.x.abs().max(at.z.abs()) < LEASH {
        return;
    }
    let jump = (at.xz().as_dvec2() / GRAIN).round() * GRAIN;
    let delta = Vec3::new(jump.x as f32, 0.0, jump.y as f32);
    world.resource_mut::<Road>().origin += jump;
    let mut all = world.query_filtered::<(&mut Transform, Option<&mut Position>, Option<&mut TranslationEasingState>), (Without<ChildOf>, Without<Stays>)>();
    for (mut transform, position, easing) in all.iter_mut(world) {
        transform.translation -= delta;
        if let Some(mut position) = position {
            position.0 -= delta;
        }
        if let Some(mut easing) = easing {
            easing.start = easing.start.map(|p| p - delta);
            easing.end = easing.end.map(|p| p - delta);
        }
    }
    juice::shift(world, delta);
    particles::shift(world, delta);
}

/// In the middle of a slip road's covered bend: out of this way's world and
/// into the next's, at the same spot of the same bend, as fast and as
/// slanted as before. Just before a physics step, as [`recentre`].
fn cross(world: &mut World) {
    let Some(at) = world.query_filtered::<&Position, With<Player>>().iter(world).next().map(|p| p.0) else { return };
    let Some(road) = world.get_resource::<Road>() else { return };
    let Some((n, y, _)) = road.slip(at) else { return };
    if y <= OPEN + ROOFED / 2.0 {
        return;
    }
    let horn = &road.way.horns[n];
    let (way, m) = horn.pair;
    let to = &route::ways()[way];
    let other = &to.horns[m];
    let ((a, along), (b, then)) = (horn.middle(road.way), other.middle(to));
    let yaw = |d: DVec3| (-d.x).atan2(-d.z);
    let angle = (yaw(then) - yaw(along)) as f32;
    let turn = Quat::from_rotation_y(angle);
    let (old, origin) = (road.zero(), (b.xz() / GRAIN).round() * GRAIN);
    let new = DVec3::new(origin.x, 0.0, origin.y);
    let place = |p: Vec3| (turn.as_dquat() * (p.as_dvec3() + old - a) + b - new).as_vec3();
    let climb = place(at).y - at.y;
    // What may be driven backwards leads there, too.
    let side = if horn.exit { other.side } else { -other.side };

    let gone: Vec<Entity> = world.query_filtered::<Entity, With<Traffic>>().iter(world).collect();
    let mut road = world.resource_mut::<Road>();
    let left = std::mem::take(&mut road.pieces).into_values().filter_map(|piece| if let Piece::Here(all) = piece { Some(all) } else { None }).flatten().chain(gone).collect::<Vec<_>>();
    road.pieces = road.next.take().filter(|next| next.0 == way).map(|next| next.1).unwrap_or_default();
    (road.way, road.origin, road.begin) = (to, origin, (other.nose + side * LANE, side as f32));
    for entity in left {
        world.entity_mut(entity).despawn();
    }

    let mut all = world.query_filtered::<(&mut Transform, Option<&mut Chase>, Option<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity)>, Option<&mut TranslationEasingState>, Option<&mut RotationEasingState>), (Or<(With<Player>, With<Chase>)>, Without<ChildOf>)>();
    for (mut transform, chase, body, easing, spinning) in all.iter_mut(world) {
        transform.translation = place(transform.translation);
        transform.rotation = turn * transform.rotation;
        if let Some(mut chase) = chase {
            chase.turn(angle, climb);
        }
        if let Some((mut position, mut rotation, mut velocity, mut spin)) = body {
            (position.0, rotation.0) = (place(position.0), turn * rotation.0);
            (velocity.0, spin.0) = (turn * velocity.0, turn * spin.0);
        }
        if let Some(mut easing) = easing {
            easing.start = easing.start.map(place);
            easing.end = easing.end.map(place);
        }
        if let Some(mut easing) = spinning {
            easing.start = easing.start.map(|r| turn * r);
            easing.end = easing.end.map(|r| turn * r);
        }
    }
    for mut state in world.query_filtered::<&mut CarState, With<Player>>().iter_mut(world) {
        state.turn(turn);
    }
    juice::wipe(world);
    particles::turn(world, place, turn);

    let s = to.along(-(place(at).as_dvec3() + new).z);
    let mut trip = world.resource_mut::<Trip>();
    (trip.was, trip.way, trip.arrived) = (Some(s), side as f32, false);
    let words = if horn.turns { "ROUND AND BACK".into() } else { format!("{}  {}", horn.number, horn.toward[0]) };
    if let Some(mut banner) = world.get_resource_mut::<Banner>().filter(|_| horn.exit) {
        banner.say(words, Color::srgb(0.55, 0.78, 1.0), 3.0);
    }
    // There must be a road under it before the next step.
    if let Err(e) = world.run_system_cached(stream) {
        error!("the road could not be laid: {e}");
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Small,
    Estate,
    Van,
    Truck,
}

const KINDS: [Kind; 4] = [Kind::Small, Kind::Estate, Kind::Van, Kind::Truck];
const COLORS: [(f32, f32, f32); 7] = [(0.10, 0.10, 0.11), (0.82, 0.83, 0.84), (0.45, 0.47, 0.50), (0.10, 0.20, 0.42), (0.55, 0.06, 0.05), (0.93, 0.93, 0.92), (0.20, 0.26, 0.20)];
/// The colliders float this far over the road, m.
const CLEAR: f32 = 0.16;

impl Kind {
    /// Of its collider.
    fn size(self) -> Vec3 {
        match self {
            Kind::Small => Vec3::new(1.75, 1.25, 4.0),
            Kind::Estate => Vec3::new(1.85, 1.30, 4.8),
            Kind::Van => Vec3::new(2.0, 2.2, 5.6),
            Kind::Truck => Vec3::new(2.5, 3.7, 15.5),
        }
    }

    fn mass(self) -> f32 {
        match self {
            Kind::Small => 1100.0,
            Kind::Estate => 1600.0,
            Kind::Van => 2300.0,
            Kind::Truck => 16000.0,
        }
    }
}

/// Somebody's car standing on `at`'s origin, its nose toward −z.
fn vehicle(shape: &mut Shape, at: Transform, kind: Kind, color: Vec3) {
    let (glass, rubber, dark) = (srgb(0.07, 0.09, 0.12), srgb(0.05, 0.05, 0.05), srgb(0.10, 0.10, 0.11));
    let (lamp, tail, plate) = (srgb(0.95, 0.95, 0.90), srgb(0.75, 0.03, 0.02) * 1.5, srgb(0.93, 0.93, 0.90));
    let size = kind.size() + Vec3::Y * CLEAR;
    let (w, h, l) = (size.x, size.y, size.z);
    let mut put = |x: f32, y: f32, z: f32, size: Vec3, color: Vec3| shape.cuboid(at * Transform::from_xyz(x, y, z), size, color);
    match kind {
        Kind::Truck => {
            // Tractor, gap, box.
            put(0.0, 1.9, -l / 2.0 + 1.15, Vec3::new(w, 2.8, 2.3), color);
            put(0.0, 2.45, -l / 2.0 - 0.01, Vec3::new(w * 0.92, 1.0, 0.04), glass);
            put(0.0, 0.8, 0.0, Vec3::new(1.0, 0.35, l - 0.4), dark);
            put(0.0, 2.45, 1.45, Vec3::new(w, h - 1.15, l - 2.9), srgb(0.88, 0.88, 0.86));
            put(0.0, 1.35, 1.45, Vec3::new(w + 0.02, 0.35, l - 2.88), color);
            for side in [-1.0f32, 1.0] {
                put(side * 0.95, 0.75, l / 2.0 + 0.02, Vec3::new(0.45, 0.16, 0.05), tail);
                put(side * 0.95, 0.85, -l / 2.0 - 0.02, Vec3::new(0.40, 0.22, 0.05), lamp);
            }
            put(0.0, 0.75, l / 2.0 + 0.02, Vec3::new(0.52, 0.12, 0.03), plate);
        }
        _ => {
            let van = kind == Kind::Van;
            let belt = if van { 1.15 } else { 0.92 };
            let foot = 0.24;
            put(0.0, (foot + belt) / 2.0, 0.0, Vec3::new(w, belt - foot, l), color);
            put(0.0, foot + 0.05, 0.0, Vec3::new(w + 0.02, 0.16, l + 0.06), dark);
            // The cabin, narrower toward the roof: windows, then the roof.
            let (front, back) = match kind {
                Kind::Small => (-0.55, l / 2.0 - 0.25),
                Kind::Estate => (-0.60, l / 2.0 - 0.15),
                _ => (-1.55, l / 2.0 - 0.02),
            };
            let (rake, tip) = (if van { 0.55 } else { 0.75 }, if kind == Kind::Small { 0.45 } else { 0.18 });
            let p = |x: f32, y: f32, z: f32| at.transform_point(Vec3::new(x, y, z));
            let (a, b, top) = (w / 2.0 - 0.05, w / 2.0 - 0.20, h - 0.02);
            let body = if van { color } else { glass };
            shape.quad([p(a, belt, front - rake), p(-a, belt, front - rake), p(-b, top, front), p(b, top, front)], glass);
            shape.quad([p(-a, belt, back), p(a, belt, back), p(b, top, back - tip), p(-b, top, back - tip)], glass);
            shape.quad([p(a, belt, back), p(a, belt, front - rake), p(b, top, front), p(b, top, back - tip)], body);
            shape.quad([p(-a, belt, front - rake), p(-a, belt, back), p(-b, top, back - tip), p(-b, top, front)], body);
            shape.quad([p(-b, top, back - tip), p(b, top, back - tip), p(b, top, front), p(-b, top, front)], color);
            let mut put = |x: f32, y: f32, z: f32, size: Vec3, color: Vec3| shape.cuboid(at * Transform::from_xyz(x, y, z), size, color);
            for side in [-1.0f32, 1.0] {
                if van {
                    put(side * (w / 2.0 - 0.10), (belt + top) / 2.0 + 0.1, front - 0.05, Vec3::new(0.10, 0.55, 0.75), glass);
                }
                put(side * (w / 2.0 - 0.24), belt - 0.18, l / 2.0 + 0.01, Vec3::new(0.38, 0.18, 0.05), tail);
                put(side * (w / 2.0 - 0.26), belt - 0.22, -l / 2.0 - 0.01, Vec3::new(0.40, 0.16, 0.05), lamp);
            }
            put(0.0, belt - 0.35, l / 2.0 + 0.02, Vec3::new(0.52, 0.12, 0.03), plate);
            put(0.0, foot + 0.18, -l / 2.0 - 0.03, Vec3::new(0.52, 0.12, 0.03), plate);
        }
    }
    let axles: &[f32] = match kind {
        Kind::Truck => &[-6.4, -3.6, 4.0, 5.2, 6.4],
        Kind::Van => &[-1.85, 1.75],
        Kind::Estate => &[-1.45, 1.40],
        Kind::Small => &[-1.25, 1.25],
    };
    let radius = if kind == Kind::Truck { 0.50 } else { 0.32 };
    for z in axles {
        for side in [-1.0f32, 1.0] {
            let hub = Transform::from_xyz(side * (w / 2.0 - 0.22) - 0.12, radius, *z).with_rotation(Quat::from_rotation_z(-FRAC_PI_2));
            shape.round(at * hub, radius, radius, 0.24, 14, rubber);
            let rim = Transform::from_xyz(side * (w / 2.0 - 0.21) - 0.12, radius, *z).with_rotation(Quat::from_rotation_z(-FRAC_PI_2));
            shape.round(at * rim, radius * 0.6, radius * 0.6, 0.24, 10, srgb(0.55, 0.56, 0.58));
        }
    }
}

/// How many others there are on the road, going the player's way and coming.
const WITH: usize = 24;
const AGAINST: usize = 16;

/// So far ahead the headlights are seen in the mirror, m.
const FLASHED: f32 = 110.0;

/// Someone else on the road.
#[derive(Component)]
struct Traffic {
    kind: Kind,
    /// 1 the way the road goes, −1 the other.
    way: f32,
    t: f64,
    /// Right of the middle, seen in its own direction.
    u: f32,
    lane: usize,
    speed: f32,
    wish: f32,
    /// Since it last changed lanes, s.
    since: f32,
    /// So long yet it wants to let somebody by who flashed at it, s.
    asked: f32,
    /// The velocity it was last given: any other means it was hit.
    given: Option<Vec3>,
    wrecked: bool,
    /// Ahead of the player, last time.
    ahead: bool,
}

/// Its colour, of [`COLORS`].
#[derive(Component)]
struct Coat(usize);

/// Which of its damages its shape shows.
#[derive(Component)]
struct Bent(u32);

/// Those who were hit look it; and a burnt one has no lights.
fn crumple(mut commands: Commands, meshes: Option<ResMut<Assets<Mesh>>>, mut cars: Query<(&Traffic, &Coat, &Damage, &mut Bent, &mut Mesh3d, Option<&Children>)>) {
    let Some(mut meshes) = meshes else { return };
    for (car, coat, damage, mut bent, mut mesh, children) in &mut cars {
        if bent.0 == damage.version {
            continue;
        }
        bent.0 = damage.version;
        let (r, g, b) = COLORS[coat.0];
        let mut shape = Shape::default();
        vehicle(&mut shape, Transform::from_xyz(0.0, -car.kind.size().y / 2.0 - CLEAR, 0.0), car.kind, srgb(r, g, b));
        mesh.0 = meshes.add(damage.bent(&damage::finer(&shape, 0.5)).mesh());
        if damage.burnt {
            for child in children.into_iter().flatten() {
                commands.entity(*child).despawn();
            }
        }
    }
}

/// What came of the drive so far.
#[derive(Resource, Default)]
struct Trip {
    /// Along the road, as the boards beside it count, m.
    driven: f64,
    /// How far along the car was last time, m.
    was: Option<f64>,
    fastest: f32,
    passed: u32,
    close: u32,
    /// Since the first metre, s.
    time: f32,
    /// 1 southwards.
    way: f32,
    arrived: bool,
    /// What the cameras cost so far, €.
    fines: u32,
    seed: u32,
}

impl Trip {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_add(1);
        hash(self.seed as i32, 3, 611)
    }
}

/// When the bot has said what it wants of the car.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BotDrives;

pub struct AutobahnPlugin;

impl Plugin for AutobahnPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Trip>()
            .init_resource::<Navi>()
            .add_systems(Build, (open, looks, raise_alps).run_if(level::at(Level::Autobahn)))
            .add_systems(
                FixedUpdate,
                (
                    (bot, back_on_road).chain().in_set(BotDrives).after(crate::circuit::bot_drives).before(reset_cars),
                    (populate, traffic, navi::guide).chain().after(drive),
                )
                    .run_if(resource_exists::<Road>),
            )
            .add_systems(FixedPostUpdate, (cross, recentre).chain().before(PhysicsSystems::First))
            .add_systems(PostUpdate, stream.before(TransformSystems::Propagate))
            .add_systems(PostUpdate, (surroundings.run_if(resource_exists::<Road>), light_again, dry_inside, lights).run_if(resource_exists::<Weather>).before(TransformSystems::Propagate).after(stream))
            .add_systems(Update, crumple.run_if(resource_exists::<Road>))
            .add_systems(Update, notes.run_if(resource_exists::<Road>.and_then(resource_exists::<Game>)));
    }
}

/// A new road from where the menu says. `RACING_KM=94` starts at that km.
fn open(mut commands: Commands, game: Option<Res<Game>>, tempomat: Option<ResMut<Tempomat>>, mut navi: ResMut<Navi>) {
    let set = std::env::var("RACING_KM").ok().and_then(|k| k.trim().parse().ok());
    // `RACING_WAY=a2` goes there.
    let chosen = std::env::var("RACING_WAY").ok().map(|key| route::named(&key));
    let w = &route::ways()[chosen.unwrap_or(game.as_ref().map_or(0, |g| g.road))];
    let km = set.unwrap_or(game.map_or(0.0, |g| g.autobahn_from()));
    // From the far end the way leads back.
    let way = if km >= w.length() { -1.0 } else { 1.0 };
    // Or wherever the way to the goal is the shorter.
    navi.fresh();
    let place = |side: f64| navi::Place { way: route::named(&w.key), side, t: w.at(km * 1000.0) };
    let way = navi.goal.as_ref().and_then(|goal| navi::better(place(1.0), goal)).map_or(way, |side| side as f32);
    commands.insert_resource(Road::from_km(w, km, way));
    commands.insert_resource(Trip { way, ..default() });
    // It doesn't drive off by itself.
    if let Some(mut tempomat) = tempomat {
        tempomat.resting = true;
    }
    commands.spawn((Name::new("Where we are"), Here, Stays, OnMap(Color::srgb(1.0, 0.15, 0.1)), Transform::default()));
}

/// How far off the Alps are drawn, m: nearly as far as the camera sees.
const HORIZON: f32 = 4700.0;

/// The Alps, always as far away.
#[derive(Component)]
struct Alps;

fn raise_alps(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    // See-through in the haze, and drawn before anything else that is.
    let look = materials.add(StandardMaterial { unlit: true, fog_enabled: false, cull_mode: None, alpha_mode: AlphaMode::Blend, depth_bias: -5000.0, ..default() });
    commands.spawn((Name::new("Alps"), Alps, Stays, Mesh3d(meshes.add(sights::alps(HORIZON, srgb(0.62, 0.71, 0.82)).mesh())), MeshMaterial3d(look), NotShadowCaster, bevy::camera::visibility::NoFrustumCulling, Transform::default(), Visibility::Hidden));
}

/// How near the Alps are, 0 to 1: they begin further south in the west.
fn alps_near((east, north): (f32, f32)) -> f32 {
    let edge = 47.56 - 0.27 * (10.2 - east).max(0.0);
    1.0 - smoothstep(0.38, 0.95, north - edge)
}

/// The Alps go along with the eye, in the south, and grow with every
/// kilometre nearer; in a tunnel the sky's light goes out.
fn surroundings(
    road: Res<Road>,
    trip: Res<Trip>,
    weather: Res<Weather>,
    mut shelter: ResMut<Shelter>,
    eye: Single<&Transform, (With<Camera3d>, Without<Alps>)>,
    mut alps: Query<(&mut Transform, &mut Visibility, &MeshMaterial3d<StandardMaterial>), With<Alps>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let w = road.way;
    let (t, _) = locate(w, road.world(eye.translation));
    let inside = w.tunnels.iter().map(|tunnel| tunnel.long as f64 * PIECE / 2.0 - (t - tunnel.middle).abs()).fold(f64::MIN, f64::max) as f32;
    let covered = road.slip(eye.translation).map_or(f64::MIN, |(_, y, _)| y - OPEN) as f32;
    shelter.0 = smoothstep(-6.0, 45.0, inside.max(covered));
    let near = alps_near(w.globe(trip.was.unwrap_or(0.0) / 1000.0));
    let seen = near * smoothstep(1500.0, 3400.0, sky::sight(&weather));
    for (mut at, mut shown, look) in &mut alps {
        shown.set_if_neq(if seen > 0.01 { Visibility::Visible } else { Visibility::Hidden });
        if seen <= 0.01 {
            continue;
        }
        let level = w.level(t) as f32;
        at.translation = eye.translation.with_y(level + (eye.translation.y - level).min(20.0) - 30.0);
        at.scale = Vec3::new(1.0, 0.25 + 0.75 * near, 1.0);
        at.rotation = Quat::from_rotation_arc(Vec3::NEG_Z, w.compass() * Vec3::Z);
        let color = sky::far_light(&weather).with_alpha(smoothstep(0.0, 0.25, seen));
        if materials.get(&look.0).is_some_and(|m| m.base_color != color)
            && let Some(mut m) = materials.get_mut(&look.0)
        {
            m.base_color = color;
        }
    }
}

/// Out of the tunnel at the latest when leaving the autobahn.
fn light_again(road: Option<Res<Road>>, mut shelter: ResMut<Shelter>) {
    if road.is_none() && shelter.0 != 0.0 {
        shelter.0 = 0.0;
    }
}

/// In a tunnel the road is dry, and holds as well as on any fine day.
fn dry_inside(road: Option<Res<Road>>, weather: Res<Weather>, grip: Option<ResMut<RoadGrip>>, car: Option<Single<&Position, With<Player>>>) {
    let (Some(mut grip), Some(car)) = (grip, car) else { return };
    let inside = road.and_then(|r| r.roof(car.0)).is_some_and(|r| r.covers(car.0));
    let holds = if inside { 1.0 } else { weather.grip() };
    if grip.0 != holds {
        grip.0 = holds;
    }
}

/// The dot on the map of the country.
#[derive(Component)]
struct Here;

fn notes(road: Res<Road>, car: Single<&Position, With<Player>>, trip: Res<Trip>, tempomat: Res<Tempomat>, weather: Res<Weather>, mut notes: ResMut<Notes>, mut game: ResMut<Game>, mut here: Query<&mut Transform, With<Here>>) {
    if game.mode != Mode::Autobahn {
        return;
    }
    let Some(km) = trip.was.map(|s| s / 1000.0) else { return };
    let w = road.way;
    for mut dot in &mut here {
        let at = w.on_map(km);
        dot.translation = Vec3::new(at.x, 0.0, at.y);
    }
    // To be gone on from another day; whole kilometres, not to write a file
    // all the time.
    if trip.driven > 1000.0 && (game.left_at != km.floor() || game.left_on != w.key) {
        game.left_at = km.floor();
        game.left_on = w.key.clone();
    }
    let clock = |s: f32| format!("{}:{:02}:{:02}", s as i32 / 3600, s as i32 / 60 % 60, s as i32 % 60);
    let ends = w.stops();
    let (goal, left) = if trip.way > 0.0 { (&ends[ends.len() - 1].name, w.length() - km) } else { (&ends[0].name, km) };
    let mut lines = vec![if trip.arrived { format!("{goal}, after {}", clock(trip.time)) } else { format!("{goal}  {:.*} km", (left < 10.0) as usize, left.max(0.0)) }];
    if let Some(city) = w.next(km, trip.way).first().filter(|c| c.name != *goal) {
        lines.push(format!("{}  {:.1} km", city.name, (city.km - km).abs()));
    }
    lines.push(format!("{}  {}", w.road(km), country::REGIONS[w.region(km)].name));
    lines.push(weather.words());
    lines.extend([
        format!("driven  {:.1} km   {}", trip.driven / 1000.0, clock(trip.time)),
        format!("average {:.0}, top {:.0} km/h", trip.driven as f32 / trip.time.max(1.0) * 3.6, trip.fastest * 3.6),
        format!("overtaken {}, close {}", trip.passed, trip.close),
    ]);
    let slip = road.slip(car.0).filter(|(n, y, _)| *y > if w.horns[*n].exit { -20.0 } else { 0.0 });
    if let Some(limit) = slip.map(|_| CALM).or(w.limit(km)) {
        lines.push(format!("limit {limit}"));
    }
    if tempomat.on {
        lines.push(format!("tempomat {}{}", tempomat.kmh, if tempomat.resting { ", waits for the throttle" } else { "" }));
    }
    if trip.fines > 0 {
        lines.push(format!("fines {} €", trip.fines));
    }
    if notes.0 != lines {
        notes.0 = lines;
    }
}

/// Keeps the road as full as it should be, around the player.
fn populate(
    mut commands: Commands,
    road: Res<Road>,
    mut trip: ResMut<Trip>,
    looks: Option<Res<Looks>>,
    player: Single<(&Position, &Rotation, &CarState), With<Player>>,
    others: Query<(Entity, &Traffic)>,
    mut started: Local<bool>,
) {
    let w = road.way;
    let (t, u) = locate(w, road.world(player.0.0));
    let facing = if (player.1.0 * Vec3::NEG_Z).dot(w.forward(t).as_vec3()) >= 0.0 { 1.0f64 } else { -1.0 };
    let speed = player.2.speed.max(0.0);
    // Who changes lanes takes up both.
    let mut taken: Vec<(f64, [f32; 2], f32)> = Vec::new();
    let mut count = [0usize; 2];
    for (entity, other) in &others {
        let off = (other.t - t) * facing;
        if !(-420.0..1750.0).contains(&off) {
            commands.entity(entity).despawn();
            continue;
        }
        count[(other.way as f64 != facing) as usize] += 1;
        taken.push((other.t, [other.u, LANES[other.lane]], other.way));
    }
    // At the very start they are spread out already.
    let fresh = others.is_empty();
    *started = !fresh;
    // More of them round the cities, fewer in the heath.
    let km = w.along(t) / 1000.0;
    let busy = 0.75 + 0.6 * country(w, km + 0.8 * facing).town;
    for (against, most) in [(false, WITH), (true, AGAINST)] {
        let most = (most as f32 * busy) as usize;
        let way = if against { -facing } else { facing } as f32;
        for _ in count[against as usize]..most {
            let lane = (trip.random() * 3.2).min(2.9) as usize;
            let lane = if trip.random() < 0.25 { 2 } else { lane };
            let kind = match (lane, trip.random()) {
                (2, r) if r < 0.60 => Kind::Truck,
                (_, r) if r < 0.45 => Kind::Estate,
                (_, r) if r < 0.80 => Kind::Small,
                _ => Kind::Van,
            };
            let wish = match (kind, lane) {
                (Kind::Truck, _) => 22.5 + 2.5 * trip.random(),
                (_, 0) => 43.0 + 14.0 * trip.random(),
                (_, 1) => 33.0 + 7.0 * trip.random(),
                _ => 27.0 + 6.0 * trip.random(),
            };
            let off = if fresh {
                70.0 + 1500.0 * trip.random()
            } else if against || wish < speed + 3.0 {
                1450.0 + 280.0 * trip.random()
            } else {
                // Faster than the player: from behind.
                -330.0 - 80.0 * trip.random()
            };
            let at = t + off as f64 * facing;
            // The player stands on the shoulder, or not.
            if taken.iter().any(|(o, us, w)| us.iter().any(|u| (u - LANES[lane]).abs() < 2.6) && *w == way && (o - at).abs() < 45.0) || (off.abs() < 60.0 && u.abs() < EDGE) {
                continue;
            }
            taken.push((at, [LANES[lane]; 2], way));
            let size = kind.size();
            let pose = traffic_pose(&road, at, way, LANES[lane], size.y);
            let mut car = commands.spawn((
                Part,
                Traffic { kind, way, t: at, u: LANES[lane], lane, speed: wish, wish, since: 0.0, asked: 0.0, given: None, wrecked: false, ahead: off > 0.0 },
                RigidBody::Dynamic,
                Collider::cuboid(size.x, size.y, size.z),
                Mass(kind.mass()),
                CollisionLayers::new(Layer::Prop, LayerMask::ALL),
                Friction::new(0.35),
                GravityScale(0.0),
                SleepingDisabled,
                pose,
            ));
            if let Some(looks) = &looks {
                // Vans are often white, trucks any colour.
                let color = if kind == Kind::Van && trip.random() < 0.6 { 5 } else { (trip.random() * (COLORS.len() as f32 - 0.01)) as usize };
                let k = KINDS.iter().position(|k| *k == kind).unwrap();
                car.insert((Coat(color), Mesh3d(looks.cars[k * COLORS.len() + color].clone()), MeshMaterial3d(looks.lacquer.clone()), Visibility::default()));
                car.with_child((ByNight, Mesh3d(looks.beams[k].clone()), MeshMaterial3d(looks.shine.clone()), NotShadowCaster, Visibility::Hidden));
            }
        }
    }
}

/// Where a car stands: along the road, right of the middle seen its way.
fn traffic_pose(road: &Road, t: f64, way: f32, u: f32, high: f32) -> Transform {
    let w = road.way;
    let at = road.local(on_road(w, t, u * way)) + Vec3::Y * (high / 2.0 + CLEAR);
    // Pitched as the road climbs.
    let climb = ((w.height(t + 2.0) - w.height(t - 2.0)) / 4.0) as f32 * way;
    let ahead = (w.forward(t).as_vec3() * way + Vec3::Y * climb).normalize();
    Transform::from_translation(at).looking_to(ahead, Vec3::Y)
}

/// Drives the others: each keeps its distance, changes lanes to get past,
/// goes back to the right, and lets the player by; sooner when flashed at.
fn traffic(
    time: Res<Time>,
    (road, weather): (Res<Road>, Option<Res<Weather>>),
    mut trip: ResMut<Trip>,
    mut banner: Option<ResMut<Banner>>,
    mut player: Single<(&Position, &LinearVelocity, &mut CarState, &CarInput), (With<Player>, Without<Traffic>)>,
    mut others: Query<(Entity, &mut Traffic, &Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut GravityScale)>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let w = road.way;
    let (my_t, my_u) = locate(w, road.world(player.0.0));
    let my_speed = player.1.0.dot(w.forward(my_t).as_vec3());
    if trip.driven > 1.0 && !trip.arrived {
        trip.time += dt;
    }
    if my_speed.abs() > 3.0 {
        trip.way = my_speed.signum();
    }
    let now = w.along(my_t);
    if let (Some(was), Some(banner)) = (trip.was, &mut banner) {
        let (before, land) = (w.region(was / 1000.0), w.region(now / 1000.0));
        if before != land {
            banner.say(country::REGIONS[land].name, Color::srgb(0.95, 0.80, 0.55), 3.0);
        }
        for (km, whose) in w.cameras.iter().copied() {
            let limit = w.limit(km).unwrap_or(999);
            // They take 3 % off.
            let over = my_speed.abs() * 3.6 * 0.97 - limit as f32;
            if whose == trip.way && (was - km * 1000.0) * (now - km * 1000.0) < 0.0 && over > 10.0 {
                let fine = [(16.0, 40), (21.0, 60), (26.0, 100), (31.0, 150), (41.0, 200), (51.0, 320), (61.0, 480), (71.0, 600), (f32::MAX, 700)].iter().find(|f| over < f.0).unwrap().1;
                trip.fines += fine;
                banner.say(format!("GEBLITZT!\n{:.0} at {limit}:  {fine} €", my_speed.abs() * 3.6), Color::srgb(1.0, 0.25, 0.2), 4.0);
            }
        }
        let passed = |km: f64| (was - km * 1000.0) * (now - km * 1000.0) < 0.0;
        if let Some(city) = w.stops().iter().find(|s| passed(s.km)) {
            let end = if trip.way > 0.0 { w.length() } else { 0.0 };
            if city.km == end && trip.driven > 20_000.0 && !trip.arrived {
                trip.arrived = true;
                banner.say(format!("{} REACHED", city.name), Color::srgb(1.0, 0.85, 0.3), 8.0);
            } else {
                banner.say(&city.name, Color::WHITE, 3.0);
            }
        }
    }
    // Set back on the road, or beside another, it has not driven there.
    trip.driven += trip.was.map_or(0.0, |was| (now - was).abs()).min(5.0);
    trip.was = Some(now);
    trip.fastest = trip.fastest.max(player.2.speed);

    struct Seen {
        entity: Option<Entity>,
        t: f64,
        /// Right of the middle, seen the road's way.
        u: f32,
        /// The lane it is changing to, seen the same.
        to: f32,
        /// Along the road's way.
        speed: f32,
        half: f32,
    }
    let mut seen: Vec<Seen> = Vec::with_capacity(WITH + AGAINST + 1);
    seen.push(Seen { entity: None, t: my_t, u: my_u, to: my_u, speed: my_speed, half: 2.2 });
    let mut draft = 0.0f32;
    for (entity, mut car, pos, rotation, velocity, _, mut gravity) in &mut others {
        // Something took it off its course: from now on it only slides.
        if !car.wrecked && car.given.is_some_and(|given| given.distance(velocity.0) > 1.2) {
            car.wrecked = true;
            if std::env::var_os("RACING_TRACE").is_some() {
                println!("wreck: {:?} t {:.0} u {:.2} lane {} way {} {:.0} m/s, given {:.1}, is {:.1}, at {:.1}", car.kind, car.t, car.u, car.lane, car.way, car.speed, car.given.unwrap(), velocity.0, pos.0);
            }
            gravity.0 = 1.3;
            // Where on its box it was hit, by which way that pushed it.
            let pushed = rotation.0.inverse() * (velocity.0 - car.given.unwrap());
            let (toward, half) = (pushed.normalize_or(Vec3::Y), car.kind.size() / 2.0);
            let at = -toward / (toward.abs() / half).max_element();
            let mut damage = Damage::of(2.0);
            damage.hit(at, toward, pushed.length(), true);
            commands.entity(entity).insert((LinearDamping(0.5), AngularDamping(0.8), damage, Bent(0)));
            if pos.0.distance(player.0.0) < 6.0 + car.kind.size().z {
                let hard = car.given.unwrap().distance(velocity.0) * (car.kind.mass() / 1400.0).min(3.0);
                player.2.wall_hits += 1;
                player.2.wall_hit = hard.min(20.0);
                if let Some(banner) = &mut banner {
                    banner.say("CRASH", Color::srgb(1.0, 0.35, 0.3), 1.2);
                }
            }
        }
        if car.wrecked {
            let (t, u) = locate(w, road.world(pos.0));
            car.t = t;
            car.u = u * car.way;
            car.speed = velocity.0.dot(w.forward(t).as_vec3()) * car.way;
        }
        // The one in front in the same lane has seen it, and those before it.
        let before = (car.t - my_t) as f32 * car.way;
        car.asked = if player.3.flash && my_speed * car.way > 5.0 && (0.0..FLASHED).contains(&before) && (car.u * car.way - my_u).abs() < 2.0 { 5.0 } else { (car.asked - dt).max(0.0) };
        let half = car.kind.size().z / 2.0;
        seen.push(Seen { entity: Some(entity), t: car.t, u: car.u * car.way, to: if car.wrecked { car.u } else { LANES[car.lane] } * car.way, speed: car.speed * car.way, half });
        // Behind something big the air is thinner.
        let back = ((car.t - my_t) as f32 * car.way - half - 2.2).max(0.0);
        if my_speed * car.way > 20.0 && (car.t - my_t) as f32 * car.way > 0.0 && (car.u * car.way - my_u).abs() < 1.7 {
            let big = if car.kind.size().y > 2.0 { 1.0 } else { 0.7 };
            draft = draft.max(big * (1.0 - (back - 6.0).max(0.0) / 30.0).clamp(0.0, 1.0));
        }
    }
    let state = &mut player.2;
    state.draft += (draft - state.draft) * 0.03;

    // In heavy rain and in fog they go slower.
    let care = weather.map_or(1.0, |w| w.care());
    let limit = |t: f64| w.limit(w.along(t) / 1000.0);
    for (n, (entity, mut car, pos, mut rotation, mut velocity, mut spin, _)) in others.iter_mut().enumerate() {
        // Passed, and how closely?
        let ahead = (car.t - my_t) as f32 * my_speed.signum() > 0.0;
        if car.ahead && !ahead && !car.wrecked && my_speed.abs() > 5.0 {
            let faster = (my_speed - car.speed * car.way).abs();
            let gap = (car.u * car.way - my_u).abs() - car.kind.size().x / 2.0 - 0.93;
            if my_speed * car.way > 0.0 {
                trip.passed += 1;
            }
            if gap < 0.9 && faster > 9.0 {
                trip.close += 1;
                state.boost = (state.boost + 0.12).min(1.0);
                if let Some(banner) = &mut banner {
                    banner.say("CLOSE!  +BOOST", Color::srgb(0.4, 0.9, 1.0), 0.8);
                }
            }
        }
        car.ahead = ahead;
        if car.wrecked {
            continue;
        }
        car.since += dt;
        let half = car.kind.size().z / 2.0;
        // The gap to the next in a lane, ahead of it and behind it, and how
        // fast those are.
        let around = |u: f32| {
            let (mut front, mut rear) = ((f32::MAX, 0.0f32), (f32::MAX, 0.0f32));
            for o in seen.iter().filter(|o| o.entity != Some(entity) && ((o.u * car.way - u).abs() < 2.2 || (o.to * car.way - u).abs() < 2.2)) {
                let off = (o.t - car.t) as f32 * car.way;
                let gap = off.abs() - half - o.half;
                let near = if off > 0.0 { &mut front } else { &mut rear };
                if gap < near.0 {
                    *near = (gap, o.speed * car.way);
                }
            }
            (front, rear)
        };
        let free = |u: f32, before: f32| {
            let (front, rear) = around(u);
            // More, where one would have to brake hard for the next.
            front.0 > before + (car.speed - front.1).max(0.0).powi(2) / 10.0 && rear.0 > 7.0 + 2.2 * (rear.1 - car.speed).max(0.0)
        };
        // Whatever is ahead where it is and where it is going.
        let (mut front, rear) = around(car.u);
        let going = around(LANES[car.lane]).0;
        if going.0 < front.0 {
            front = going;
        }
        let leftmost = if car.kind == Kind::Truck { 1 } else { 0 };
        let settled = (car.u - LANES[car.lane]).abs() < 0.2;
        if settled && car.asked == 0.0 && car.since > 1.2 && car.lane > leftmost && front.0 < 14.0 + 2.0 * car.speed && front.1 < car.wish - 1.5 && free(LANES[car.lane - 1], 18.0 + 0.6 * car.speed) {
            car.lane -= 1;
            car.since = 0.0;
        } else if settled && car.lane < 2 {
            // Keep right; and sooner with someone pushing from behind.
            let pushed = rear.0 < 45.0 && rear.1 > car.speed + 2.0;
            let (rest, room) = if car.asked > 0.0 {
                (0.3, 5.0 + 0.2 * car.speed)
            } else if pushed { (0.6, 8.0 + 0.3 * car.speed) } else { (4.0, 40.0 + 2.6 * car.speed) };
            if car.since > rest && free(LANES[car.lane + 1], room) {
                car.lane += 1;
                car.since = 0.0;
            }
        }
        // For those who decide after it. The first seen is the player.
        seen[n + 1].to = LANES[car.lane] * car.way;
        let step = 1.5 * dt;
        car.u += (LANES[car.lane] - car.u).clamp(-step, step);
        // The intelligent driver model: up to the speed it wants, never
        // nearer than it can stop.
        let closing = car.speed - front.1;
        let want = 5.0 + (car.speed * 1.1 + car.speed * closing / 7.0).max(0.0);
        // Most keep to the limit, more or less.
        let wish = match limit(car.t) {
            Some(most) => car.wish.min(most as f32 / 3.6 * (0.95 + 0.0045 * car.wish)),
            None => car.wish,
        } * care;
        let free_road = 1.0 - (car.speed / wish).powi(4).min(3.0);
        let push = 1.8 * (free_road - (want / front.0.max(1.0)).powi(2));
        car.speed = (car.speed + push.clamp(-9.0, 1.8) * dt).max(0.0);
        // On the slanted road, `t` goes a little slower than the car.
        let pace = 1.0 / (1.0 + w.slant(car.t).powi(2)).sqrt();
        car.t += car.speed as f64 * dt as f64 * car.way as f64 * pace;
        let to = traffic_pose(&road, car.t, car.way, car.u, car.kind.size().y);
        let mut v = (to.translation - pos.0) / dt;
        // After the world moved, or a pause: there at once is still right.
        if v.length() > 150.0 {
            v = to.rotation * Vec3::NEG_Z * car.speed;
        }
        velocity.0 = v;
        spin.0 = Vec3::ZERO;
        rotation.0 = to.rotation;
        car.given = Some(v);
    }
}

/// `R`: onto the hard shoulder, the right way round for that side.
fn back_on_road(road: Res<Road>, mut cars: Query<(&CarInput, &mut Position, &mut Rotation), With<Player>>) {
    for (input, mut pos, mut rot) in &mut cars {
        if input.reset {
            let to = beside(&road, pos.0);
            // The reset itself lifts it by 1.5 m.
            (pos.0, rot.0) = (to.translation - Vec3::Y * 0.8, to.rotation);
        }
    }
}

/// The bot: fast, in whichever lane is free the furthest; and off the road
/// where the navigation says so.
fn bot(bot: Option<Res<Bot>>, road: Res<Road>, navi: Res<Navi>, others: Query<&Traffic>, mut lane: Local<usize>, mut cars: Query<(&CarSpec, &CarState, &Position, &Rotation, &mut CarInput), With<Player>>) {
    if !bot.is_some_and(|b| b.0) {
        return;
    }
    let w = road.way;
    for (spec, state, pos, rot, mut input) in &mut cars {
        let (t, u) = locate(w, road.world(pos.0));
        let speed = state.speed.max(0.0);
        let slip = road.slip(pos.0);
        let way = match slip {
            // Round the bend it soon goes across to the road.
            Some((n, y, _)) if y > 0.0 => w.horns[n].side as f32,
            _ if (rot.0 * Vec3::NEG_Z).dot(w.forward(t).as_vec3()) < 0.0 => -1.0,
            _ => 1.0,
        };
        let u = u * way;
        // The slip road to follow: that it is on, or the next to take, once
        // there is a lane to it.
        let take = navi.exit(road.index()).filter(|n| w.horns[*n].side as f32 == way);
        let left = take.map_or(f64::MAX, |n| (w.horns[n].nose - t) * w.horns[n].out);
        let along = match (slip, take) {
            (Some((n, y, _)), _) if y > 0.0 || road.leaving(pos.0).is_some() => Some((n, y)),
            (_, Some(n)) if left < LANE - 4.0 && left > 0.0 => Some((n, -left)),
            _ => None,
        };
        // On the shoulder it has no lane yet.
        let mine = if u > LINES[1] { 3 } else { *lane };
        // Free road ahead in a lane, and how fast it ends; nobody beside.
        let look = |k: usize| {
            let mut free = (400.0f32, 90.0f32);
            for o in others.iter().filter(|o| (o.u * o.way * way - LANES[k]).abs() < 2.6) {
                let off = (o.t - t) as f32 * way;
                let half = o.kind.size().z / 2.0 + 2.2;
                if off.abs() < half + 5.0 + 0.1 * speed && k != mine {
                    return (0.0, 0.0);
                }
                if off > 0.0 && off - half < free.0 {
                    free = (off - half, o.speed * o.way * way);
                }
            }
            free
        };
        let near: Vec<usize> = (0..3usize).filter(|k| k.abs_diff(mine) <= 1).collect();
        let settled = mine < 3 && (u - LANES[mine]).abs() < 0.8;
        if left < 1500.0 {
            // To the right in time.
            if settled && mine < 2 && look(mine + 1).0 > 25.0 {
                *lane = mine + 1;
            }
        } else if settled
            && let Some(best) = near.into_iter().max_by(|a, b| look(*a).0.total_cmp(&look(*b).0))
            && look(best).0 > look(mine).0 + 25.0
        {
            *lane = best;
        }
        // Back onto the road as soon as somebody lets it.
        let waits = mine == 3 && along.is_none() && look(2).0 < 30.0;
        if mine == 3 {
            *lane = 2;
        }
        let (gap, theirs) = if waits || along.is_some() { (400.0, 90.0) } else { look(*lane) };
        let mut most = if gap < 390.0 { (theirs.max(0.0).powi(2) + 2.0 * 7.0 * (gap - 12.0).max(0.0)).sqrt() } else { 90.0 };
        if let Some(calm) = road.calm(pos.0, take.filter(|_| left < 900.0), 3.0) {
            most = most.min(calm);
        }
        if waits {
            most = most.min(33.0);
        }
        let ahead = 12.0 + 0.75 * speed as f64;
        let target = match along {
            Some((n, y)) => {
                let horn = &w.horns[n];
                horn.at(w, if horn.exit { y + ahead } else { y - ahead }).0
            }
            None => on_road(w, t + way as f64 * ahead, way * if waits { SHOULDER } else { LANES[*lane] }),
        };
        let error = most - speed;
        let reset = input.reset;
        *input = CarInput {
            throttle: (0.5 * error).clamp(0.0, 1.0),
            brake: (-0.15 * error).clamp(0.0, 1.0),
            steer: steer_to(spec, speed, pos.0, rot.0, road.local(target)),
            boost: (gap > 200.0 && along.is_none() && state.boost > 0.3 && error > 5.0) as i32 as f32,
            reset,
            ..default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{car::{PHYSICS_HZ, car_bundle}, circuit::LapTimer};

    fn first() -> &'static Way {
        &route::ways()[0]
    }

    fn by_key(key: &str) -> &'static Way {
        &route::ways()[route::named(key)]
    }

    fn app(bot: bool) -> (App, Entity) {
        app_from(bot, Road::default())
    }

    fn app_from(bot: bool, road: Road) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, crate::SimPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / PHYSICS_HZ)))
            .insert_resource(road)
            .insert_resource(Bot(bot));
        let from = start(app.world());
        let car = app.world_mut().spawn((car_bundle(CarSpec::default(), from), LapTimer::default(), Player)).id();
        app.finish();
        app.cleanup();
        (app, car)
    }

    #[test]
    fn places_are_found_again() {
        let w = first();
        for (t, u) in [(0.0, 3.0), (12_345.6, -12.0), (-90_000.0, 16.0), (4_000_000.0, 7.0)] {
            let (back, right) = locate(w, on_road(w, t, u));
            assert!((back - t).abs() < 0.05 && (right - u).abs() < 0.02, "{t}, {u} became {back}, {right}");
        }
    }

    /// Pieces meet without a gap or a step, wherever along the road.
    #[test]
    fn pieces_fit_together() {
        let start = |key: &str| (by_key(key).first / PIECE) as i64;
        for (w, k) in [(first(), -7i64), (first(), 0), (first(), 9_999), (by_key("a8"), start("a8") + 40), (by_key("a96"), start("a96") + 97)] {
            let (a, b) = (plan(w, k), plan(w, k + 1));
            let last = |s: &Shape, a: DVec3| s.positions.iter().map(|p| Vec3::from_array(*p).as_dvec3() + a).collect::<Vec<_>>();
            for (one, two) in [(last(&a.asphalt, a.anchor), last(&b.asphalt, b.anchor)), (last(&a.land, a.anchor), last(&b.land, b.anchor))] {
                let seam = -(k + 1) as f64 * PIECE;
                for p in one.iter().filter(|p| (p.z - seam).abs() < 0.01) {
                    let gap = two.iter().map(|q| p.distance(*q)).fold(f64::MAX, f64::min);
                    assert!(gap < 0.01, "a gap of {gap} at {p}");
                }
            }
        }
    }

    /// The bot drives through several moves of the origin: the car must not
    /// notice them.
    #[test]
    fn the_world_moves_and_nobody_notices() {
        let w = first();
        let (mut app, car) = app(true);
        let mut before: Option<(Vec3, f32, bool)> = None;
        let (mut moves, mut origin) = (0, app.world().resource::<Road>().origin);
        for step in 0..(150.0 * PHYSICS_HZ) as usize {
            app.update();
            let world = app.world();
            let at = world.resource::<Road>().origin;
            let state = world.get::<CarState>(car).unwrap();
            let v = world.get::<LinearVelocity>(car).unwrap().0;
            let grounded = state.wheels.iter().filter(|w| w.grounded).count() >= 2;
            let y = world.get::<Position>(car).unwrap().0.y;
            let (t, u) = locate(w, world.resource::<Road>().world(world.get::<Position>(car).unwrap().0));
            assert!((y as f64 - w.height(t)).abs() < 2.5, "step {step}: {y} m up, the road is at {}", w.height(t));
            assert!(u.abs() < RAIL, "step {step}: off the road at {u}");
            if at != origin {
                moves += 1;
                let (old, _, stood) = before.unwrap();
                assert!((v - old).length() < 0.6, "move {moves}: from {old} to {v} m/s");
                assert!(grounded == stood, "move {moves}: the wheels lost the road");
                origin = at;
            }
            before = Some((v, y, grounded));
        }
        let trip = app.world().resource::<Trip>();
        println!("{:.1} km, {} moves, top {:.0} km/h, passed {}, close {}", trip.driven / 1000.0, moves, trip.fastest * 3.6, trip.passed, trip.close);
        assert!(moves >= 2 && trip.driven > 5000.0 && trip.passed > 5);
        // The boards beside the road and the trip agree.
        let boards = trip.was.unwrap() - w.along(0.0);
        assert!((trip.driven - boards).abs() < 20.0, "{} m driven, {boards} m by the boards", trip.driven);
    }

    /// With the tempomat the car keeps the speed set, and the limit's from
    /// the sign on: over the free road into Hamburg and the tunnel's cutting.
    #[test]
    fn the_tempomat_keeps_the_speed() {
        let w = first();
        let (mut app, car) = app_from(false, Road::from_km(first(), 26.0, 1.0));
        *app.world_mut().resource_mut::<Tempomat>() = Tempomat { on: true, kmh: 160, resting: false };
        let (mut held, mut limited) = (0, 0);
        for step in 0..(75.0 * PHYSICS_HZ) as usize {
            app.update();
            let world = app.world();
            let (pos, rot) = (world.get::<Position>(car).unwrap().0, world.get::<Rotation>(car).unwrap().0);
            let speed = world.get::<CarState>(car).unwrap().speed * 3.6;
            let (t, _) = locate(w, world.resource::<Road>().world(pos));
            let km = w.along(t) / 1000.0;
            let most = w.limit(km).unwrap_or(160).min(160) as f32;
            assert!(speed < most + 3.0, "{speed} km/h at km {km}, {most} allowed");
            if step > 25 * PHYSICS_HZ as usize {
                held += (speed > 157.0) as usize;
                limited += (km > 28.0 && speed > 117.0) as usize;
            }
            // Somebody steers, down the empty hard shoulder.
            let target = world.resource::<Road>().local(on_road(w, t + 12.0 + 0.2 * speed as f64, SHOULDER));
            let steer = steer_to(&CarSpec::default(), speed / 3.6, pos, rot, target);
            app.world_mut().get_mut::<CarInput>(car).unwrap().steer = steer;
        }
        let state = app.world().get::<CarState>(car).unwrap();
        assert!(state.rpm < 4500.0, "{} rpm in gear {}, only to keep the speed", state.rpm, state.gear);
        println!("held 160 for {} s, 120 for {} s", held / PHYSICS_HZ as usize, limited / PHYSICS_HZ as usize);
        assert!(held > 8 * PHYSICS_HZ as usize && limited > 10 * PHYSICS_HZ as usize);
    }

    /// All the ways, from end to end: nothing sticks out of the road, and no
    /// climb a truck could not do.
    #[test]
    fn the_whole_way_is_sound() {
        let sound = |w: &Way| {
            let mut wrong: Vec<String> = Vec::new();
            let end = w.at(w.length() * 1000.0 + 5000.0);
            let mut t = w.first - 5000.0;
            while t < end {
                let mut check = |ok: bool, what: String| if !ok { wrong.push(format!("{} km {:.2}: {what}", w.name, w.along(t) / 1000.0)) };
                let climb = (w.height(t + 8.0) - w.height(t - 8.0)) / 16.0;
                check(climb.abs() < 0.085, format!("a climb of {climb:.3}"));
                let radius = 1.0 / ((w.slant(t + 8.0) - w.slant(t - 8.0)) / 16.0).abs();
                check(radius > 700.0, format!("a bend of {radius:.0} m"));
                for u in [-24.0f32, -16.0, -9.0, 0.0, 9.0, 16.0, 24.0] {
                    // The land's rows lie across the world, the road's across the road.
                    let same = t + u as f64 * w.slant(t) / (1.0 + w.slant(t).powi(2)).sqrt();
                    let rise = ground(w, t, u, false).1 as f64 - w.height(same);
                    check(rise < -0.1 || u.abs() > 20.0, format!("land {rise:.2} over the road at {u}"));
                    if w.underground((t / PIECE).floor() as i64) {
                        let roof = ground(w, t, u, true).1 as f64 - w.height(same);
                        check(roof > 8.0, format!("the tunnel's roof is {roof:.1} m up at {u}"));
                    }
                }
                t += 16.0;
            }
            wrong
        };
        let wrong: Vec<String> = std::thread::scope(|scope| {
            let all: Vec<_> = route::ways().iter().map(|w| scope.spawn(move || sound(w))).collect();
            all.into_iter().flat_map(|one| one.join().unwrap()).collect()
        });
        for what in wrong.iter().step_by(1 + wrong.len() / 60) {
            println!("{what}");
        }
        assert!(wrong.is_empty(), "{} places are wrong", wrong.len());
    }

    /// Over the bridges and through the tunnels.
    #[test]
    fn the_sights_can_be_driven_past() {
        let old = [(13.0, 1.0f32), (33.0, 1.0), (167.7, -1.0), (196.3, 1.0), (200.0, 1.0)].map(|(km, way)| (first(), km, way));
        // The first bridge or tunnel of some of the others.
        let new = ["a8", "a45", "a3", "a96", "a20"].map(by_key).map(|w| {
            let t = w.tunnels.first().map(|t| t.middle).unwrap_or_else(|| w.bridges[0].middle);
            (w, w.along(t) / 1000.0 - 0.45, 1.0f32)
        });
        for (w, km, way) in old.into_iter().chain(new) {
            let (mut app, car) = app_from(true, Road::from_km(w, km, way));
            for _ in 0..(22.0 * PHYSICS_HZ) as usize {
                app.update();
            }
            let world = app.world();
            let (t, u) = locate(w, world.resource::<Road>().world(world.get::<Position>(car).unwrap().0));
            let gone = (w.along(t) / 1000.0 - km) * way as f64;
            let over = world.get::<Position>(car).unwrap().0.y as f64 - w.height(t);
            assert!(gone > 0.7 && u.abs() < RAIL && over.abs() < 1.5, "{} from km {km}: {gone} km further, {u} m aside, {over} m up", w.name);
        }
    }

    /// Nowhere does the land stick out of a slip road, or a tree grow on it.
    #[test]
    fn the_slip_roads_are_clear() {
        let clear = |w: &'static Way| {
            let mut wrong: Vec<String> = Vec::new();
            // Of every junction one of each kind of horn is enough.
            for horn in w.horns.iter().step_by(3) {
                let (first, last) = (((horn.nose - 300.0) / PIECE).floor() as i64, ((horn.nose + 300.0) / PIECE).floor() as i64);
                let pieces: Vec<Plan> = (first..=last).map(|k| plan(w, k)).collect();
                // Every corner of the land's triangles that lie under it.
                for piece in &pieces {
                    let p = |i: u32| Vec3::from_array(piece.land.positions[i as usize]).as_dvec3() + piece.anchor;
                    let near: Vec<[DVec3; 3]> = piece.land.indices.chunks(3).map(|t| [p(t[0]), p(t[1]), p(t[2])]).filter(|t| (t[0] - horn.at(w, OPEN).0).length() < 420.0).collect();
                    for n in 0..70 {
                        let y = 5.0 * n as f64 + 40.0;
                        let (_, out) = horn.at(w, y);
                        for aside in [-4.0, 0.0, 4.0] {
                            let q = horn.beside(w, y, aside * if y < OPEN { 0.8 } else { 1.0 });
                            for t in &near {
                                let (a, b, c) = (t[0].xz(), t[1].xz(), t[2].xz());
                                let area = (b - a).perp_dot(c - a);
                                let (u, v) = ((q.xz() - a).perp_dot(c - a) / area, (b - a).perp_dot(q.xz() - a) / area);
                                if area.abs() > 1e-6 && u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                                    let over = t[0].y + (t[1].y - t[0].y) * u + (t[2].y - t[0].y) * v - q.y;
                                    if over > -0.1 {
                                        wrong.push(format!("{} {}: land {over:.2} over it at {y}, {aside}, going {out:.1}", w.name, horn.name));
                                    }
                                }
                            }
                        }
                    }
                    for (at, ..) in &piece.trunks {
                        if let Some((y, aside)) = horn.find(w, at.as_dvec3() + piece.anchor) {
                            wrong.push(format!("{} {}: a tree at {y:.0}, {aside:.1}", w.name, horn.name));
                        }
                    }
                }
            }
            wrong
        };
        let wrong: Vec<String> = std::thread::scope(|scope| {
            let all: Vec<_> = route::ways().iter().map(|w| scope.spawn(move || clear(w))).collect();
            all.into_iter().flat_map(|one| one.join().unwrap()).collect()
        });
        for what in wrong.iter().step_by(1 + wrong.len() / 40) {
            println!("{what}");
        }
        assert!(wrong.is_empty(), "{} places are wrong", wrong.len());
    }

    /// The bot follows the navigation from one way onto others: round the
    /// covered bends, and the car notices nothing.
    #[test]
    fn one_can_change_from_the_a3_to_the_a4() {
        change("a3", 25.6, 1.0, "AACHEN", 27.36, 75.0);
    }

    #[test]
    fn one_can_change_from_the_a7_to_the_a8() {
        change("a7", 168.6, -1.0, "AUGSBURG", 166.75, 70.0);
    }

    #[test]
    fn one_can_turn_round() {
        change("a96", 24.0, 1.0, "MEMMINGEN", 24.0, 120.0);
    }

    /// Follows the navigation for so many seconds, by a junction at that km.
    fn change(key: &str, km: f64, side: f32, goal: &str, junction: f64, seconds: f64) {
        {
            let w = by_key(key);
            let (mut app, car) = app_from(true, Road::from_km(w, km, side));
            app.world_mut().resource_mut::<Navi>().go(Some(goal.into()));
            let mut changes = vec![w.name.clone()];
            let (mut before, mut slowest): (Option<(Vec3, bool)>, f32) = (None, 999.0);
            let mut now = app.world().resource::<Road>().way;
            let turned = junction == km;
            let mut exit = None;
            for step in 0..(seconds * PHYSICS_HZ) as usize {
                app.update();
                let world = app.world();
                let road = world.resource::<Road>();
                let (at, rot) = (world.get::<Position>(car).unwrap().0, world.get::<Rotation>(car).unwrap().0);
                let state = world.get::<CarState>(car).unwrap();
                // As the car itself sees it, the same in every world.
                let v = rot.inverse() * world.get::<LinearVelocity>(car).unwrap().0;
                let grounded = state.wheels.iter().filter(|w| w.grounded).count() >= 3;
                let high = match road.slip(at) {
                    Some((n, y, _)) => road.way.horns[n].at(road.way, y).0.y,
                    None => {
                        let (t, u) = locate(road.way, road.world(at));
                        assert!(u.abs() < RAIL, "{key} to {goal}, step {step}: off the road at {u}");
                        road.way.height(t)
                    }
                };
                assert!((at.y as f64 - high).abs() < 1.3, "{key} to {goal}, step {step}: {} m over the road, slip {:?}", at.y as f64 - high, road.slip(at));
                if !std::ptr::eq(now, road.way) {
                    changes.push(road.way.name.clone());
                    let (old, stood) = before.unwrap();
                    assert!((v - old).length() < 0.6 && stood && grounded, "{key} to {goal}: from {old} to {v}, {stood}, {grounded}");
                    now = road.way;
                }
                let navi = world.resource::<Navi>();
                if navi.exit(road.index()) != exit {
                    exit = navi.exit(road.index());
                    let (t, u) = locate(road.way, road.world(at));
                    let name = exit.map(|n| format!("{} at {:.0}", road.way.horns[n].name, road.way.horns[n].nose));
                    println!("{key} to {goal}, {:.1} s: at {t:.0}, {u:.1}, {:.0} km/h, slip {:?}, next {name:?} in {:.0} m", step as f64 / PHYSICS_HZ, state.speed * 3.6, road.slip(at), navi.left);
                }
                if step > 1500 {
                    slowest = slowest.min(state.speed);
                }
                assert!(state.wall_hits == 0, "{key} to {goal}, step {step}: into the wall, slip {:?}", road.slip(at));
                before = Some((v, grounded));
            }
            let navi = app.world().resource::<Navi>();
            println!("{key} to {goal}: {changes:?}, slowest {:.0} km/h, {:?} left", slowest * 3.6, navi.route.as_ref().map(|r| r.far));
            if turned {
                assert!(changes.len() == 1 && app.world().resource::<Trip>().way == -side || navi.goal.is_none(), "it did not turn");
            } else {
                assert!(changes.len() == 2, "{key} to {goal}: {changes:?}, still {:?}", navi.route);
            }
        }
    }

    /// Without the player's doing nobody crashes, in the plain or in the hills.
    /// Somebody slow in the left lane goes aside for the headlights, long
    /// before going back to the right by itself.
    #[test]
    fn flashing_clears_the_lane() {
        let after = |flash: bool| {
            let (mut app, me) = app(false);
            for _ in 0..PHYSICS_HZ as usize {
                app.update();
            }
            let w = first();
            let all: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<Traffic>>().iter(app.world()).collect();
            let (slow, rest) = all.split_first().unwrap();
            for other in rest {
                app.world_mut().despawn(*other);
            }
            let here = {
                let road = app.world().resource::<Road>();
                locate(w, road.world(app.world().get::<Position>(me).unwrap().0)).0
            };
            let place = traffic_pose(app.world().resource::<Road>(), here, 1.0, LANES[0], 1.2);
            (app.world_mut().get_mut::<Position>(me).unwrap().0, app.world_mut().get_mut::<Rotation>(me).unwrap().0) = (place.translation, place.rotation);
            {
                let mut car = app.world_mut().get_mut::<Traffic>(*slow).unwrap();
                *car = Traffic { kind: car.kind, way: 1.0, t: here + 50.0, u: LANES[0], lane: 0, speed: 27.0, wish: 27.0, since: 0.0, asked: 0.0, given: None, wrecked: false, ahead: true };
            }
            for step in 0..(8.0 * PHYSICS_HZ) as usize {
                app.world_mut().get_mut::<LinearVelocity>(me).unwrap().0 = place.rotation * Vec3::NEG_Z * 27.0;
                app.world_mut().get_mut::<CarInput>(me).unwrap().flash = flash;
                app.update();
                if app.world().get::<Traffic>(*slow).unwrap().lane > 0 {
                    return step as f64 / PHYSICS_HZ;
                }
            }
            8.0
        };
        let (asked, by_itself) = (after(true), after(false));
        println!("it goes aside after {asked:.1} s, by itself after {by_itself:.1} s");
        assert!(asked < 1.0 && by_itself > 3.0);
    }

    #[test]
    fn traffic_flows() {
        for (w, km) in [(first(), 0.0), (first(), 93.0), (by_key("a2"), 12.0), (by_key("a3"), 14.0), (by_key("a9"), 96.0)] {
        let (mut app, _) = app_from(false, Road::from_km(w, km, 1.0));
        for _ in 0..(60.0 * PHYSICS_HZ) as usize {
            app.update();
        }
        let (mut all, mut wrecks, mut slow) = (0, 0, 0);
        for car in app.world_mut().query::<&Traffic>().iter(app.world()) {
            all += 1;
            wrecks += car.wrecked as i32;
            slow += (car.speed < 15.0) as i32;
        }
        assert!(all > 25 && wrecks == 0 && slow <= 2, "{} km {km}: {all} cars, {wrecks} wrecked, {slow} slow", w.name);
        }
    }

    #[test]
    fn what_a_piece_costs() {
        let w = first();
        let from = std::time::Instant::now();
        for k in 0..12 {
            std::hint::black_box(plan(w, k));
        }
        println!("a piece takes {:.1} ms to work out", from.elapsed().as_secs_f32() * 1000.0 / 12.0);
    }
}
