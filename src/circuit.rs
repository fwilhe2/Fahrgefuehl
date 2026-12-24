//! The circuit: a closed loop of road east of the proving ground, with a
//! fast sweeper, a chicane, a hairpin, a crest and a banked turn, walls on
//! both sides, and a lap timer.
//!
//! Everything comes from one centreline, sampled every [`STEP`] metres
//! from a list of straights and arcs: the road's collider and mesh, the
//! walls, the paint, the timing lines, where a reset puts the car and the
//! line the bot drives. Two of the straights are sized so the loop closes.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    car::{CarInput, CarSpec, CarState, Layer, RoadGrip, reset_cars},
    controls::{Bot, Player},
    tracks::{self, Bed, TRACKS, Track},
};

/// Road width, m.
pub const WIDTH: f32 = 13.0;
/// Distance between centreline samples, m.
pub const STEP: f32 = 2.0;
/// The road's surface sits this far above the ground, m.
const LIFT: f32 = 0.04;
/// Wall height above the road's edge, and thickness, m.
pub const WALL_HEIGHT: f32 = 0.9;
pub const WALL_THICK: f32 = 0.8;
/// The grid: where a car starts, this far before the line, m.
const GRID: f32 = 25.0;

enum Segment {
    /// Length, and the height of a crest over its middle.
    Straight(f32, f32),
    /// Radius, turn in degrees (positive left), banking in degrees.
    Arc(f32, f32, f32),
}

/// The loop, starting at (400, −20) heading −z. `link` and `back` are
/// the two straights sized to close it.
fn layout(link: f32, back: f32) -> Vec<Segment> {
    use Segment::*;
    vec![
        Straight(480.0, 0.0),
        Arc(180.0, -90.0, 0.0), // the sweeper
        Straight(120.0, 0.0),
        Arc(45.0, 30.0, 0.0), // the chicane
        Arc(45.0, -60.0, 0.0),
        Arc(45.0, 30.0, 0.0),
        Straight(260.0, 0.0),
        Arc(25.0, -180.0, 0.0), // the hairpin
        Straight(60.0, 0.0),
        Arc(70.0, 35.0, 0.0),
        Arc(70.0, -35.0, 0.0),
        Straight(link, 0.0),
        Arc(60.0, 90.0, 0.0),
        Straight(back, 2.5), // over the crest
        Arc(80.0, -180.0, 14.0), // the banked turn
    ]
}

const ORIGIN: Vec2 = Vec2::new(400.0, -20.0);

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// On the road's surface, in the middle.
    pub pos: Vec3,
    /// Level, along the road and across it to the right.
    pub forward: Vec3,
    pub right: Vec3,
    /// Banking, rad: positive raises the left edge.
    pub lean: f32,
    /// 1/radius, positive turning left.
    pub curvature: f32,
}

impl Sample {
    /// A point across the road: −WIDTH/2 is the left edge.
    pub fn across(&self, u: f32, lift: f32) -> Vec3 {
        self.pos + self.right * u - Vec3::Y * (u * self.lean.tan()) + Vec3::Y * lift
    }
}

#[derive(Resource)]
pub struct Circuit {
    pub track: &'static Track,
    pub samples: Vec<Sample>,
    pub length: f32,
    /// Sample indices of the start line and the two sector lines.
    pub lines: [usize; 3],
    /// Speed the bot aims for at each sample, m/s.
    pub plan: Vec<f32>,
    /// The racing line: how far right of the middle it runs, m.
    pub ideal: Vec<f32>,
}

impl Circuit {
    /// The first circuit.
    pub fn build() -> Self {
        Self::of(&TRACKS[0])
    }

    pub fn of(track: &'static Track) -> Self {
        let points = (track.points)();
        let samples = if points.is_empty() {
            let (end, _) = walk(&layout(0.0, 0.0));
            let link = end.x - ORIGIN.x;
            let back = ORIGIN.y - end.y;
            walk(&layout(link, back)).1
        } else {
            follow(&tracks::curve(&points, STEP), track)
        };
        let length = samples.len() as f32 * STEP;
        let at = |s: f32| ((s.rem_euclid(length)) / STEP) as usize % samples.len();
        let lines = [at(track.line), at(track.line + length / 3.0), at(track.line + 2.0 * length / 3.0)];
        let ideal = racing_line(&samples);
        let plan = speed_plan(&samples, &ideal);
        Self { track, samples, length, lines, plan, ideal }
    }

    pub fn wrap(&self, i: isize) -> usize {
        i.rem_euclid(self.samples.len() as isize) as usize
    }

    /// The sample nearest `pos` (level distance), searching near `hint`
    /// first; and how far away it is.
    pub fn nearest(&self, pos: Vec3, hint: Option<usize>) -> (usize, f32) {
        let flat = |i: usize| (self.samples[i].pos - pos).with_y(0.0).length();
        // Height counts too: where the road crosses itself, the one it is on.
        let far = |i: usize| self.samples[i].pos.distance_squared(pos);
        let best = |range: &mut dyn Iterator<Item = usize>| {
            let i = range.map(|i| (i, far(i))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
            (i, flat(i))
        };
        if let Some(h) = hint {
            let near = best(&mut (-40..=40).map(|d| self.wrap(h as isize + d)));
            if near.1 < WIDTH {
                return near;
            }
        }
        best(&mut (0..self.samples.len()))
    }

    /// Whether there is a kerb under a point near sample `i`: at the edges
    /// in and just after the bends.
    pub fn on_kerb(&self, i: usize, pos: Vec3) -> bool {
        let sample = &self.samples[i];
        let u = (pos - sample.pos).dot(sample.right).abs();
        let bend = (0..15).any(|d| self.samples[self.wrap(i as isize - d)].curvature.abs() > 1.0 / 100.0);
        bend && u > WIDTH / 2.0 - 1.25 && u < WIDTH / 2.0
    }

    /// Where a car starts: on the grid, facing the line.
    pub fn grid(&self) -> Transform {
        let sample = self.samples[self.wrap(self.lines[0] as isize - (GRID / STEP) as isize)];
        Transform::from_translation(sample.pos + Vec3::Y * 0.7).looking_to(sample.forward, Vec3::Y)
    }

    /// The corners of the circuit, x and z.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        self.samples.iter().fold((Vec2::MAX, Vec2::MIN), |(low, high), s| (low.min(s.pos.xz()), high.max(s.pos.xz())))
    }

    /// The sample this far past the start line, m.
    pub fn at_line(&self, metres: f32) -> Sample {
        self.samples[self.wrap(self.lines[0] as isize + (metres / STEP).round() as isize)]
    }

    /// A car's pose on the road this far past the start line, m.
    pub fn along(&self, metres: f32) -> Transform {
        let sample = self.at_line(metres);
        Transform::from_translation(sample.pos + Vec3::Y * 0.62).looking_to(sample.forward, Vec3::Y)
    }

    /// How far down the walls of a piece of road reach, given how high its
    /// edge is there.
    pub fn foot(&self, edge: f32) -> f32 {
        match self.track.bed {
            Bed::Flat => 0.0,
            Bed::Land => edge - 11.0,
            Bed::Pillars => if edge > 1.6 { edge - DECK } else { 0.0 },
        }
    }

    /// Distance from the start line, along the loop, m.
    pub fn from_line(&self, i: usize) -> f32 {
        self.wrap(i as isize - self.lines[0] as isize) as f32 * STEP
    }
}

/// How thick a road on pillars is, m.
pub const DECK: f32 = 1.1;

/// Samples of a road through `points`, a step apart: which way it goes,
/// how it bends, and the banking for that.
fn follow(points: &[Vec3], track: &Track) -> Vec<Sample> {
    let n = points.len();
    let at = |i: usize, d: isize| points[(i as isize + d).rem_euclid(n as isize) as usize];
    let bend: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b, c) = (at(i, -3).xz(), at(i, 0).xz(), at(i, 3).xz());
            let (u, v, w) = (b - a, c - b, c - a);
            let k = -2.0 * u.perp_dot(v) / (u.length() * v.length() * w.length());
            // As good as straight.
            if k.abs() < 1.0 / 1500.0 { 0.0 } else { k }
        })
        .collect();
    let (most, full) = track.bank;
    let bank: Vec<f32> = bend.iter().map(|k| -(k / full).clamp(-1.0, 1.0) * most.to_radians()).collect();
    (0..n)
        .map(|i| {
            // Eased in over 40 m either way.
            const EASE: isize = 20;
            let (mut lean, mut all) = (0.0, 0.0);
            for d in -EASE..=EASE {
                let w = 0.5 + 0.5 * (PI * d as f32 / (EASE + 1) as f32).cos();
                lean += w * bank[(i as isize + d).rem_euclid(n as isize) as usize];
                all += w;
            }
            let lean = lean / all;
            let forward = (at(i, 1) - at(i, -1)).with_y(0.0).normalize();
            Sample {
                pos: points[i] + Vec3::Y * (LIFT + 0.5 * WIDTH * lean.tan().abs()),
                forward,
                right: forward.cross(Vec3::Y),
                lean,
                curvature: bend[i],
            }
        })
        .collect()
}

/// Samples the layout; returns where it ends and the samples.
fn walk(layout: &[Segment]) -> (Vec2, Vec<Sample>) {
    let mut p = ORIGIN;
    let mut heading = 0.0f32;
    let mut samples = Vec::new();
    let dir = |a: f32| Vec2::new(-a.sin(), -a.cos());
    let push = |p: Vec2, heading: f32, height: f32, lean: f32, curvature: f32, samples: &mut Vec<Sample>| {
        let f = dir(heading);
        let forward = Vec3::new(f.x, 0.0, f.y);
        let centre = height + LIFT + 0.5 * WIDTH * lean.tan().abs();
        samples.push(Sample {
            pos: Vec3::new(p.x, centre, p.y),
            forward,
            right: forward.cross(Vec3::Y),
            lean,
            curvature,
        });
    };
    for segment in layout {
        match *segment {
            Segment::Straight(length, crest) => {
                let n = (length / STEP).round().max(1.0) as usize;
                let ds = length / n as f32;
                for k in 0..n {
                    let t = (k as f32 / n as f32 - 0.15) / 0.7;
                    let h = if (0.0..=1.0).contains(&t) { crest * 0.5 * (1.0 - (2.0 * PI * t).cos()) } else { 0.0 };
                    push(p, heading, h, 0.0, 0.0, &mut samples);
                    p += dir(heading) * ds;
                }
            }
            Segment::Arc(radius, degrees, bank) => {
                let turn = degrees.to_radians();
                let length = radius * turn.abs();
                let n = (length / STEP).round().max(2.0) as usize;
                let da = turn / n as f32;
                for k in 0..n {
                    let t = (k as f32 + 0.5) / n as f32;
                    // Banking eases in and out over a quarter of the turn each.
                    let ease = (t.min(1.0 - t) / 0.25).min(1.0);
                    let lean = -turn.signum() * bank.to_radians() * ease * ease * (3.0 - 2.0 * ease);
                    push(p, heading, 0.0, lean, turn.signum() / radius, &mut samples);
                    p += dir(heading + da / 2.0) * (length / n as f32);
                    heading += da;
                }
            }
        }
    }
    (p, samples)
}

/// The fastest the racing line can be driven at each sample: what its
/// bend allows, and braking for the bends after it.
fn speed_plan(samples: &[Sample], ideal: &[f32]) -> Vec<f32> {
    const LATERAL: f32 = 20.5;
    const BRAKING: f32 = 19.0;
    const CREST: f32 = 18.0;
    let n = samples.len();
    let at = |i: usize| (samples[i % n].pos + samples[i % n].right * ideal[i % n]).xz();
    // The line's bend, over 12 m either way.
    let bend: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b, c) = (at(i + n - 6), at(i), at(i + 6));
            let (u, v, w) = (b - a, c - b, c - a);
            2.0 * u.perp_dot(v).abs() / (u.length() * v.length() * w.length()).max(1e-3)
        })
        .collect();
    let mut plan: Vec<f32> = (0..n)
        .map(|i| {
            let k = (0..5).map(|d| bend[(i + n + d - 2) % n]).fold(0.0, f32::max);
            let bank = samples[i].lean.abs().sin() * 9.81 * 1.5;
            // Over a crest, not so fast that it takes off for long.
            let y = |d: usize| samples[(i + n + d - 6) % n].pos.y;
            let crest = ((2.0 * y(6) - y(0) - y(12)) / (6.0 * STEP).powi(2)).max(0.0);
            ((LATERAL + bank) / k.max(1e-4)).sqrt().min(90.0).min((CREST / crest.max(1e-5)).sqrt())
        })
        .collect();
    // Backwards twice round, so braking carries over the loop's end.
    for k in (0..2 * n).rev() {
        let i = k % n;
        let next = plan[(i + 1) % n];
        plan[i] = plan[i].min((next * next + 2.0 * BRAKING * STEP).sqrt());
    }
    plan
}

/// The line that bends least within the road: out, in to the apex, out
/// again. Found by letting a band of points settle.
fn racing_line(samples: &[Sample]) -> Vec<f32> {
    const EVERY: usize = 4;
    const ROOM: f32 = WIDTH / 2.0 - 1.9;
    let posts: Vec<(Vec2, Vec2)> = samples.iter().step_by(EVERY).map(|s| (s.pos.xz(), s.right.xz())).collect();
    let n = posts.len();
    let mut off = vec![0.0f32; n];
    let mut points: Vec<Vec2> = posts.iter().map(|p| p.0).collect();
    for _ in 0..12_000 {
        for i in 0..n {
            let at = |d: isize| points[(i as isize + d).rem_euclid(n as isize) as usize];
            // Mostly the bend's own gradient, and a little pull to be short.
            let bend = at(-2) - 4.0 * at(-1) + 6.0 * at(0) - 4.0 * at(1) + at(2);
            let pull = 2.0 * at(0) - at(-1) - at(1);
            let push = -(bend * 0.11 + pull * 0.004).dot(posts[i].1);
            off[i] = (off[i] + push).clamp(-ROOM, ROOM);
            points[i] = posts[i].0 + posts[i].1 * off[i];
        }
    }
    (0..samples.len())
        .map(|i| {
            let (k, t) = (i / EVERY, (i % EVERY) as f32 / EVERY as f32);
            let at = |d: usize| off[(k + n + d - 1) % n];
            let (a, b, c, d) = (at(0), at(1), at(2), at(3));
            0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - 3.0 * c + d - a) * t * t * t)
        })
        .collect()
}

/// The road, the walls and the timing: physics only. Visuals come from
/// [`crate::roadside::RoadsideVisuals`].
pub fn spawn_circuit(commands: &mut Commands, circuit: &Circuit) {
    let n = circuit.samples.len();
    let mut vertices = Vec::with_capacity(2 * n);
    for sample in &circuit.samples {
        vertices.push(sample.across(-WIDTH / 2.0, 0.0));
        vertices.push(sample.across(WIDTH / 2.0, 0.0));
    }
    let indices = (0..n as u32)
        .flat_map(|i| {
            let j = (i + 1) % n as u32;
            [[2 * i, 2 * i + 1, 2 * j], [2 * i + 1, 2 * j + 1, 2 * j]]
        })
        .collect();
    commands.spawn((
        Name::new("Road"),
        RigidBody::Static,
        Collider::trimesh(vertices, indices),
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        Friction::new(0.05),
        Transform::default(),
    ));
    // Each wall is one surface all the way round: its inner face, its top
    // and its back. In blocks, a car leaning on it caught on every joint.
    for side in [-1.0f32, 1.0] {
        let mut vertices = Vec::with_capacity(4 * n);
        for sample in &circuit.samples {
            let edge = sample.across(side * WIDTH / 2.0, 0.0);
            let (top, back) = (edge.y + WALL_HEIGHT, sample.right * side * WALL_THICK);
            let foot = circuit.foot(edge.y) - 0.5;
            vertices.extend([edge.with_y(foot), edge.with_y(top), (edge + back).with_y(top), (edge + back).with_y(foot)]);
        }
        let mut indices = Vec::with_capacity(6 * n);
        for i in 0..n as u32 {
            let (a, b) = (4 * i, 4 * ((i + 1) % n as u32));
            for k in 0..3 {
                // Facing out of the wall.
                let quad = [[a + k, b + k, a + k + 1], [b + k, b + k + 1, a + k + 1]];
                indices.extend(if side > 0.0 { quad.map(|[x, y, z]| [x, z, y]) } else { quad });
            }
        }
        commands.spawn((
            Name::new("Wall"),
            RigidBody::Static,
            Collider::trimesh_with_config(vertices, indices, TrimeshFlags::FIX_INTERNAL_EDGES),
            CollisionLayers::new(Layer::Static, LayerMask::ALL),
            Friction::new(0.05),
            Transform::default(),
        ));
    }
}

/// A lap timer for a car on the circuit.
#[derive(Component, Default, Clone, Debug)]
pub struct LapTimer {
    /// The sample the car is at, while it is on the circuit.
    pub at: Option<usize>,
    from_line: f32,
    lap_start: Option<f64>,
    /// Sector lines passed this lap.
    sector: usize,
    sector_start: f64,
    pub laps: u32,
    pub current: [Option<f32>; 3],
    pub last_sectors: [Option<f32>; 3],
    pub last: Option<f32>,
    pub best: Option<f32>,
    pub best_sectors: [Option<f32>; 3],
    /// The last sector line crossed: which, its time and the change on the best.
    pub split: Option<(usize, f32, Option<f32>, f64)>,
    pub now: f64,
}

impl LapTimer {
    /// Seconds into the running lap.
    pub fn running(&self) -> Option<f32> {
        self.lap_start.map(|t| (self.now - t) as f32)
    }
}

pub struct CircuitPlugin;

impl Plugin for CircuitPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (reset_onto_road.before(reset_cars), bot_drives.before(crate::car::drive), time_laps.after(crate::car::drive)),
        );
    }
}

/// Follows each car round the circuit and times its laps.
fn time_laps(time: Res<Time>, circuit: Option<Res<Circuit>>, mut cars: Query<(&Position, &mut LapTimer)>) {
    let Some(circuit) = circuit else { return };
    let now = time.elapsed_secs_f64();
    for (pos, mut timer) in &mut cars {
        timer.now = now;
        let (i, distance) = circuit.nearest(pos.0, timer.at);
        if distance > WIDTH {
            timer.at = None;
            continue;
        }
        let d = circuit.from_line(i);
        let before = timer.from_line;
        let fresh = timer.at.is_none();
        timer.at = Some(i);
        timer.from_line = d;
        if fresh {
            continue;
        }
        let step = d - before;
        let third = circuit.length / 3.0;
        // Over the line, forwards.
        if step < -circuit.length / 2.0 {
            if let Some(start) = timer.lap_start
                && timer.sector == 2
            {
                let lap = (now - start) as f32;
                let sector = (now - timer.sector_start) as f32;
                split(&mut timer, 2, sector, now);
                timer.last_sectors = timer.current;
                timer.last = Some(lap);
                timer.best = Some(timer.best.map_or(lap, |b| b.min(lap)));
                timer.laps += 1;
            }
            timer.lap_start = Some(now);
            timer.sector_start = now;
            timer.sector = 0;
            timer.current = [None; 3];
            continue;
        }
        if timer.lap_start.is_none() || !(0.0..50.0).contains(&step) {
            continue;
        }
        for k in 1..3 {
            let line = third * k as f32;
            if timer.sector == k - 1 && before < line && d >= line {
                let sector = (now - timer.sector_start) as f32;
                split(&mut timer, k - 1, sector, now);
                timer.sector = k;
                timer.sector_start = now;
            }
        }
    }
}

fn split(timer: &mut LapTimer, k: usize, time: f32, now: f64) {
    let delta = timer.best_sectors[k].map(|b| time - b);
    timer.current[k] = Some(time);
    timer.best_sectors[k] = Some(timer.best_sectors[k].map_or(time, |b| b.min(time)));
    timer.split = Some((k, time, delta, now));
}

/// A reset on the circuit puts the car back in the middle of the road,
/// facing the right way.
pub fn reset_onto_road(circuit: Option<Res<Circuit>>, mut cars: Query<(&CarInput, &LapTimer, &mut Position, &mut Rotation)>) {
    let Some(circuit) = circuit else { return };
    for (input, timer, mut pos, mut rot) in &mut cars {
        if !input.reset {
            continue;
        }
        let (i, distance) = circuit.nearest(pos.0, timer.at);
        // From the proving ground there is no way back but driving.
        if circuit.track.bed == Bed::Flat && circuit.track.key == TRACKS[0].key && distance > WIDTH + 10.0 {
            continue;
        }
        let sample = circuit.samples[i];
        pos.0 = sample.pos + Vec3::Y * 0.7;
        rot.0 = Transform::default().looking_to(sample.forward, Vec3::Y).rotation;
    }
}

pub fn bot_drives(
    bot: Option<Res<Bot>>,
    circuit: Option<Res<Circuit>>,
    road: Option<Res<RoadGrip>>,
    mut cars: Query<(&CarSpec, &CarState, &Position, &Rotation, &LapTimer, &mut CarInput), With<Player>>,
) {
    let (Some(bot), Some(circuit)) = (bot, circuit) else { return };
    if !bot.0 {
        return;
    }
    for (spec, state, pos, rot, timer, mut input) in &mut cars {
        let reset = input.reset;
        *input = pilot(&circuit, spec, state, pos.0, rot.0, timer.at, Aim { pace: road.as_ref().map_or(1.0, |r| r.0.sqrt() * 0.985), ..default() });
        input.reset = reset;
    }
}

/// Grip times gravity of the car the speed plan is made for.
const PLANNED_GRIP: f32 = 1.75 * 1.5;

/// How a driver takes the circuit.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    /// Metres right of the racing line.
    pub offset: f32,
    /// Share of the planned speed.
    pub pace: f32,
    /// Never faster than this, m/s.
    pub limit: f32,
}

impl Default for Aim {
    fn default() -> Self {
        Self { offset: 0.0, pace: 1.0, limit: f32::MAX }
    }
}

/// The stick for driving to a point: the arc through it, as a share of the
/// tightest turn the car can do.
pub fn steer_to(spec: &CarSpec, speed: f32, pos: Vec3, rot: Quat, target: Vec3) -> f32 {
    let local = rot.inverse() * (target - pos);
    let alpha = local.x.atan2(-local.z);
    if alpha.abs() > 1.4 {
        return alpha.signum();
    }
    let wheel = (2.0 * spec.wheelbase * alpha.sin() / local.with_y(0.0).length().max(1.0)).atan();
    (speed * wheel.tan() / spec.wheelbase / spec.max_yaw(speed).max(0.01)).clamp(-1.0, 1.0)
}

/// Room for a car's middle either side of the road's, m.
const LANE: f32 = WIDTH / 2.0 - 1.5;

/// Drives the circuit: steers at a point ahead on the racing line, and
/// holds the planned speed. For the rivals, the bench, and to watch.
pub fn pilot(circuit: &Circuit, spec: &CarSpec, state: &CarState, pos: Vec3, rot: Quat, at: Option<usize>, aim: Aim) -> CarInput {
    let (i, _) = circuit.nearest(pos, at);
    let speed = state.speed.max(0.0);
    let line = |i: usize| (circuit.ideal[i] + aim.offset).clamp(-LANE, LANE);
    let ahead = circuit.wrap(i as isize + ((5.0 + 0.36 * speed) / STEP) as isize);
    let target = circuit.samples[ahead].across(line(ahead), 0.0);
    let local = rot.inverse() * (target - pos);
    // Pure pursuit: the wheel angle for the arc through the target point.
    let reach = local.with_y(0.0).length().max(1.0);
    let alpha = local.x.atan2(-local.z);
    let mut wheel = (2.0 * spec.wheelbase * alpha.sin() / reach).atan();
    // That ignores the tyres' slip, so the car runs wide at speed: steer
    // back toward the line as well.
    let sample = &circuit.samples[i];
    let off = (pos - sample.pos).dot(sample.right) - line(i);
    wheel += (-off / (speed + 5.0)).atan();
    // The stick asks for a yaw rate: the arc's, as a share of the most.
    let yaw = speed * wheel.tan() / spec.wheelbase;
    let steer = (yaw / spec.max_yaw(speed).max(0.01)).clamp(-1.0, 1.0);
    // Speed: what the plan wants a little ahead, the car's reaction time.
    let soon = circuit.wrap(i as isize + ((0.35 * speed) / STEP) as isize + 1);
    // Off the line the bends are tighter.
    let wide = 1.0 - 0.02 * aim.offset.abs().min(4.0);
    // The plan is for the car as it comes; one that holds less is driven
    // slower into the bends: speed goes with the root of the grip.
    let holds = (spec.grip * spec.gravity_scale / PLANNED_GRIP).min(1.0).sqrt();
    let error = (circuit.plan[soon] * aim.pace * wide * holds).min(aim.limit) - speed;
    // A slower driver is slower on the straights too.
    let most = (1.0 - 2.2 * (1.0 - aim.pace)).clamp(0.4, 1.0);
    CarInput {
        throttle: (error * 0.5 + 0.3).clamp(0.0, most),
        brake: (-error * 0.4 - 0.1).clamp(0.0, 1.0),
        steer,
        ..default()
    }
}

/// `T`: from the circuit to the proving ground and back.
pub fn switch_ground(
    keys: Res<ButtonInput<KeyCode>>,
    circuit: Option<Res<Circuit>>,
    mut cars: Query<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut CarState, &mut crate::damage::Damage, &mut LapTimer), With<Player>>,
) {
    // The proving ground lies beside the first circuit only.
    let Some(circuit) = circuit.filter(|c| c.track.key == TRACKS[0].key) else { return };
    if !keys.just_pressed(KeyCode::KeyT) {
        return;
    }
    for (mut pos, mut rot, mut lin, mut ang, mut state, mut damage, mut timer) in &mut cars {
        let to = if timer.at.is_some() { Transform::from_xyz(0.0, 0.8, 0.0) } else { circuit.grid() };
        pos.0 = to.translation;
        rot.0 = to.rotation;
        lin.0 = Vec3::ZERO;
        ang.0 = Vec3::ZERO;
        *state = CarState::default();
        *damage = default();
        *timer = LapTimer::default();
    }
}

/// For the HUD: m:ss.mmm.
pub fn clock(t: f32) -> String {
    let minutes = (t / 60.0).floor();
    format!("{}:{:06.3}", minutes as u32, t - minutes * 60.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loop_closes() {
        let circuit = Circuit::build();
        let (first, last) = (circuit.samples[0], *circuit.samples.last().unwrap());
        let gap = (first.pos - (last.pos + last.forward * STEP)).with_y(0.0).length();
        assert!(gap < 0.5, "gap {gap}");
        assert!(first.forward.dot(last.forward) > 0.99);
    }

    #[test]
    fn the_racing_line_stays_on_the_road_and_uses_it() {
        let circuit = Circuit::build();
        let most = circuit.ideal.iter().fold(0.0f32, |m, o| m.max(o.abs()));
        assert!(most < WIDTH / 2.0 - 1.5 && most > 3.5, "furthest from the middle {most}");
        // In the hairpin (a right turn) it touches the inside.
        let tight = circuit.samples.iter().zip(&circuit.ideal).filter(|(s, _)| s.curvature < -1.0 / 30.0).map(|(_, o)| *o).fold(f32::MIN, f32::max);
        assert!(tight > 3.0, "hairpin apex at {tight}");
    }

    /// Every circuit can be driven: it closes, its bends are wide enough,
    /// its slopes gentle, and it keeps clear of itself.
    #[test]
    fn the_circuits_are_sound() {
        for track in &TRACKS {
            let circuit = Circuit::of(track);
            let (s, n) = (&circuit.samples, circuit.samples.len());
            for i in 0..n {
                let next = &s[(i + 1) % n];
                let step = s[i].pos.xz().distance(next.pos.xz());
                assert!((1.5..2.5).contains(&step), "{}: a step of {step} at {}", track.name, i * 2);
                assert!((next.pos.y - s[i].pos.y).abs() / step < 0.16, "{}: steep at {}", track.name, i * 2);
                assert!(s[i].curvature.abs() < 1.0 / 22.0, "{}: tight at {}", track.name, i * 2);
                assert!(s[i].forward.dot(next.forward) > 0.99, "{}: a corner at {}", track.name, i * 2);
                for j in (i + 40..n).step_by(3) {
                    let round = (j - i).min(n - (j - i));
                    let apart = s[i].pos.xz().distance(s[j].pos.xz());
                    let over = (s[i].pos.y - s[j].pos.y).abs();
                    assert!(round < 40 || apart > WIDTH + 14.0 || over > 7.0, "{}: {apart:.0} m apart, {over:.1} m over at {} and {}", track.name, i * 2, j * 2);
                }
            }
            // Level and straight where the grid and the gantry are.
            for metres in [-36.0, -30.0, 0.0, 60.0, 90.0] {
                let sample = circuit.at_line(metres);
                assert!(sample.pos.y < 0.4 && sample.curvature.abs() < 0.002, "{}: the start at {metres}: {sample:?}", track.name);
            }
        }
    }

    #[test]
    fn nearest_finds_the_road() {
        let circuit = Circuit::build();
        let sample = circuit.samples[500];
        let (i, d) = circuit.nearest(sample.pos + sample.right * 3.0, None);
        assert!((i as isize - 500).abs() <= 1 && (d - 3.0).abs() < 0.5);
    }
}
