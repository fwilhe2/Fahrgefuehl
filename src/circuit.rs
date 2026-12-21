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
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    car::{CarInput, CarSpec, CarState, Layer, reset_cars},
    controls::{Bot, Player},
};

/// Road width, m.
pub const WIDTH: f32 = 13.0;
/// Distance between centreline samples, m.
pub const STEP: f32 = 2.0;
/// The road's surface sits this far above the ground, m.
const LIFT: f32 = 0.04;
/// Wall height above the road's edge, and thickness, m.
const WALL_HEIGHT: f32 = 0.9;
const WALL_THICK: f32 = 0.8;
/// The timing line is this far along the loop, m.
const START_AT: f32 = 40.0;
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
    pub samples: Vec<Sample>,
    pub length: f32,
    /// Sample indices of the start line and the two sector lines.
    pub lines: [usize; 3],
    /// Speed the bot aims for at each sample, m/s.
    pub plan: Vec<f32>,
}

impl Circuit {
    pub fn build() -> Self {
        let (end, _) = walk(&layout(0.0, 0.0));
        let link = end.x - ORIGIN.x;
        let back = ORIGIN.y - end.y;
        let (_, samples) = walk(&layout(link, back));
        let length = samples.len() as f32 * STEP;
        let at = |s: f32| ((s.rem_euclid(length)) / STEP) as usize % samples.len();
        let lines = [at(START_AT), at(START_AT + length / 3.0), at(START_AT + 2.0 * length / 3.0)];
        let plan = speed_plan(&samples);
        Self { samples, length, lines, plan }
    }

    pub fn wrap(&self, i: isize) -> usize {
        i.rem_euclid(self.samples.len() as isize) as usize
    }

    /// The sample nearest `pos` (level distance), searching near `hint`
    /// first; and how far away it is.
    pub fn nearest(&self, pos: Vec3, hint: Option<usize>) -> (usize, f32) {
        let flat = |i: usize| (self.samples[i].pos - pos).with_y(0.0).length();
        let best = |range: &mut dyn Iterator<Item = usize>| range.map(|i| (i, flat(i))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        if let Some(h) = hint {
            let near = best(&mut (-40..=40).map(|d| self.wrap(h as isize + d)));
            if near.1 < WIDTH {
                return near;
            }
        }
        best(&mut (0..self.samples.len()))
    }

    /// Where a car starts: on the grid, facing the line.
    pub fn grid(&self) -> Transform {
        let sample = self.samples[self.wrap(self.lines[0] as isize - (GRID / STEP) as isize)];
        Transform::from_translation(sample.pos + Vec3::Y * 0.7).looking_to(sample.forward, Vec3::Y)
    }

    /// A car's pose on the road this far past the start line, m.
    pub fn along(&self, metres: f32) -> Transform {
        let sample = self.samples[self.wrap(self.lines[0] as isize + (metres / STEP).round() as isize)];
        Transform::from_translation(sample.pos + Vec3::Y * 0.62).looking_to(sample.forward, Vec3::Y)
    }

    /// Distance from the start line, along the loop, m.
    fn from_line(&self, i: usize) -> f32 {
        self.wrap(i as isize - self.lines[0] as isize) as f32 * STEP
    }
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

/// The fastest the bot can take each sample: what the corner allows, and
/// braking for the corners after it.
fn speed_plan(samples: &[Sample]) -> Vec<f32> {
    const LATERAL: f32 = 12.0;
    const BRAKING: f32 = 11.0;
    let n = samples.len();
    // Curvature smoothed over ±3 samples, so a short arc isn't missed.
    let mut plan: Vec<f32> = (0..n)
        .map(|i| {
            let k = (0..7).map(|d| samples[(i + n + d - 3) % n].curvature.abs()).fold(0.0, f32::max);
            let bank = samples[i].lean.abs().sin() * 9.81 * 1.5;
            ((LATERAL + bank) / k.max(1e-4)).sqrt().min(90.0)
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

/// The road, the walls and the timing: physics only. Visuals come from
/// [`CircuitVisuals`].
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
    for side in [-1.0f32, 1.0] {
        let parts = (0..n)
            .map(|i| {
                let (a, b) = (wall_foot(circuit, i, side), wall_foot(circuit, (i + 1) % n, side));
                let top = circuit.samples[i].across(side * WIDTH / 2.0, 0.0).y.max(circuit.samples[(i + 1) % n].across(side * WIDTH / 2.0, 0.0).y)
                    + WALL_HEIGHT;
                let along = b - a;
                let mid = (a + b) / 2.0 + Vec3::Y * top / 2.0;
                let rotation = Quat::from_rotation_arc(Vec3::NEG_Z, along.normalize());
                (mid, rotation, Collider::cuboid(WALL_THICK, top, along.length() + 0.1))
            })
            .collect();
        commands.spawn((
            Name::new("Wall"),
            RigidBody::Static,
            Collider::compound(parts),
            CollisionLayers::new(Layer::Static, LayerMask::ALL),
            Friction::new(0.05),
            Transform::default(),
        ));
    }
}

/// The middle of a wall's foot, level with the ground, at sample `i`.
fn wall_foot(circuit: &Circuit, i: usize, side: f32) -> Vec3 {
    let sample = &circuit.samples[i];
    (sample.pos + sample.right * side * (WIDTH / 2.0 + WALL_THICK / 2.0)).with_y(0.0)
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
        if distance > WIDTH + 10.0 {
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
    mut cars: Query<(&CarSpec, &CarState, &Position, &Rotation, &LapTimer, &mut CarInput), With<Player>>,
) {
    let (Some(bot), Some(circuit)) = (bot, circuit) else { return };
    if !bot.0 {
        return;
    }
    for (spec, state, pos, rot, timer, mut input) in &mut cars {
        let reset = input.reset;
        *input = pilot(&circuit, spec, state, pos.0, rot.0, timer.at);
        input.reset = reset;
    }
}

/// Drives the circuit: steers at a point ahead on the centreline, and
/// holds the planned speed. For the bench, and to watch.
pub fn pilot(circuit: &Circuit, spec: &CarSpec, state: &CarState, pos: Vec3, rot: Quat, at: Option<usize>) -> CarInput {
    let (i, _) = circuit.nearest(pos, at);
    let speed = state.speed.max(0.0);
    let ahead = circuit.wrap(i as isize + ((6.0 + 0.45 * speed) / STEP) as isize);
    let target = circuit.samples[ahead].pos;
    let local = rot.inverse() * (target - pos);
    // Pure pursuit: the wheel angle for the arc through the target point.
    let reach = local.with_y(0.0).length().max(1.0);
    let alpha = local.x.atan2(-local.z);
    let mut wheel = (2.0 * spec.wheelbase * alpha.sin() / reach).atan();
    // That ignores the tyres' slip, so the car runs wide at speed: steer
    // back toward the centreline as well.
    let sample = &circuit.samples[i];
    let off = (pos - sample.pos).dot(sample.right);
    wheel += (-1.2 * off / (speed + 5.0)).atan();
    // The stick asks for a yaw rate: the arc's, as a share of the most.
    let yaw = speed * wheel.tan() / spec.wheelbase;
    let steer = (yaw / spec.max_yaw(speed).max(0.01)).clamp(-1.0, 1.0);
    // Speed: what the plan wants a little ahead, the car's reaction time.
    let soon = circuit.wrap(i as isize + ((0.4 * speed) / STEP) as isize + 1);
    let error = circuit.plan[soon] - speed;
    CarInput {
        throttle: (error * 0.5 + 0.3).clamp(0.0, 1.0),
        brake: (-error * 0.4 - 0.1).clamp(0.0, 1.0),
        steer,
        ..default()
    }
}

/// Meshes for the road, its paint, the walls and the start gantry.
pub struct CircuitVisuals;

impl Plugin for CircuitVisuals {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, dress);
    }
}

/// Triangle strips into one mesh.
#[derive(Default)]
struct Strips {
    positions: Vec<Vec3>,
    indices: Vec<u32>,
}

impl Strips {
    /// A strip through pairs of points: each pair runs across, the pairs
    /// follow each other along. Faces the side the pairs' first point is
    /// to the left of, looking along.
    fn strip(&mut self, pairs: impl IntoIterator<Item = (Vec3, Vec3)>) {
        let first = self.positions.len() as u32;
        for (a, b) in pairs {
            self.positions.push(a);
            self.positions.push(b);
        }
        let count = (self.positions.len() as u32 - first) / 2;
        for k in 0..count.saturating_sub(1) {
            let (i, j) = (first + 2 * k, first + 2 * k + 2);
            self.indices.extend([i, i + 1, j, i + 1, j + 1, j]);
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions.iter().map(|p| p.to_array()).collect::<Vec<_>>())
            .with_inserted_indices(Indices::U32(self.indices))
            .with_computed_smooth_normals()
    }
}

fn dress(
    mut commands: Commands,
    circuit: Option<Res<Circuit>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(circuit) = circuit else { return };
    let samples = &circuit.samples;
    let n = samples.len();
    let mut material = |color: Color, roughness: f32| {
        materials.add(StandardMaterial { base_color: color, perceptual_roughness: roughness, double_sided: true, cull_mode: None, ..default() })
    };
    let asphalt = material(Color::srgb(0.16, 0.16, 0.17), 0.85);
    let white = material(Color::srgb(0.88, 0.88, 0.85), 0.7);
    let red = material(Color::srgb(0.75, 0.1, 0.08), 0.7);
    let yellow = material(Color::srgb(0.9, 0.75, 0.1), 0.7);
    let black = material(Color::srgb(0.03, 0.03, 0.03), 0.7);
    let concrete = material(Color::srgb(0.66, 0.66, 0.63), 0.9);
    let stripe = material(Color::srgb(0.32, 0.4, 0.62), 0.8);

    let mut spawn = |commands: &mut Commands, strips: Strips, material: &Handle<StandardMaterial>| {
        commands.spawn((Mesh3d(meshes.add(strips.mesh())), MeshMaterial3d(material.clone()), Transform::default()));
    };
    let around = |from: usize, count: usize| (0..=count).map(move |k| (from + k) % n);

    // The road: one strip all the way round, in pieces so each stays small.
    let mut road = Strips::default();
    for chunk in (0..n).step_by(100) {
        road.strip(around(chunk, 100.min(n - chunk)).map(|i| (samples[i].across(-WIDTH / 2.0, 0.0), samples[i].across(WIDTH / 2.0, 0.0))));
    }
    spawn(&mut commands, road, &asphalt);

    // Edge lines, and kerbs inside the tighter corners.
    let paint = |strips: &mut Strips, from: usize, count: usize, u0: f32, u1: f32| {
        strips.strip(around(from, count).map(|i| (samples[i].across(u0, 0.012), samples[i].across(u1, 0.012))));
    };
    let mut lines = Strips::default();
    for chunk in (0..n).step_by(100) {
        for u in [-WIDTH / 2.0 + 0.3, WIDTH / 2.0 - 0.6] {
            paint(&mut lines, chunk, 100.min(n - chunk), u, u + 0.3);
        }
    }
    // A dashed centre line: 4 m of paint, 4 m gap.
    for i in (0..n).step_by(4) {
        paint(&mut lines, i, 2, -0.12, 0.12);
    }
    let (mut kerb_red, mut kerb_white) = (Strips::default(), Strips::default());
    for i in 0..n {
        let k = samples[i].curvature;
        if k.abs() < 1.0 / 100.0 {
            continue;
        }
        // Inside of the turn: left for a left turn.
        let (u0, u1) = if k > 0.0 { (-WIDTH / 2.0, -WIDTH / 2.0 + 1.2) } else { (WIDTH / 2.0 - 1.2, WIDTH / 2.0) };
        paint(if (i / 2) % 2 == 0 { &mut kerb_red } else { &mut kerb_white }, i, 1, u0, u1);
    }
    // The start line, chequered, and the two sector lines.
    let (mut chequer_white, mut chequer_black, mut sectors) = (Strips::default(), Strips::default(), Strips::default());
    let line = circuit.lines[0];
    for row in 0..2 {
        let s = samples[line];
        for col in 0..13 {
            let u = -WIDTH / 2.0 + col as f32;
            let back = s.forward * (row as f32 * 1.0);
            let a = s.across(u, 0.014) + back;
            let b = s.across(u + 1.0, 0.014) + back;
            let target = if (row + col) % 2 == 0 { &mut chequer_white } else { &mut chequer_black };
            target.strip([(a, b), (a - s.forward, b - s.forward)]);
        }
    }
    for &i in &circuit.lines[1..] {
        paint(&mut sectors, i, 1, -WIDTH / 2.0, WIDTH / 2.0);
    }
    spawn(&mut commands, lines, &white);
    spawn(&mut commands, kerb_red, &red);
    spawn(&mut commands, kerb_white, &white);
    spawn(&mut commands, chequer_white, &white);
    spawn(&mut commands, chequer_black, &black);
    spawn(&mut commands, sectors, &yellow);

    // Walls: inner face, top and outer face, in 10 m panels of two colours.
    let (mut plain, mut striped) = (Strips::default(), Strips::default());
    for side in [-1.0f32, 1.0] {
        for (panel, from) in (0..n).step_by(5).enumerate() {
            let strips = if panel % 2 == 0 { &mut plain } else { &mut striped };
            let count = 5.min(n - from);
            let edge = |i: usize| samples[i].across(side * WIDTH / 2.0, 0.0);
            let top = |i: usize| edge(i).y + WALL_HEIGHT;
            let inner = |i: usize| (samples[i].pos + samples[i].right * side * WIDTH / 2.0).with_y(0.0);
            let outer = |i: usize| inner(i) + samples[i].right * side * WALL_THICK;
            strips.strip(around(from, count).map(|i| (inner(i), inner(i).with_y(top(i)))));
            strips.strip(around(from, count).map(|i| (inner(i).with_y(top(i)), outer(i).with_y(top(i)))));
            strips.strip(around(from, count).map(|i| (outer(i).with_y(top(i)), outer(i))));
        }
    }
    spawn(&mut commands, plain, &concrete);
    spawn(&mut commands, striped, &stripe);

    // A gantry over the start line.
    let s = samples[line];
    let post = meshes.add(Cuboid::new(0.6, 7.0, 0.6));
    let beam = meshes.add(Cuboid::new(WIDTH + 4.0, 1.2, 0.8));
    let facing = Transform::default().looking_to(s.forward, Vec3::Y).rotation;
    for side in [-1.0, 1.0] {
        let at = (s.pos + s.right * side * (WIDTH / 2.0 + WALL_THICK + 0.8)).with_y(3.5);
        commands.spawn((Mesh3d(post.clone()), MeshMaterial3d(concrete.clone()), Transform::from_translation(at).with_rotation(facing)));
    }
    commands.spawn((
        Mesh3d(beam),
        MeshMaterial3d(red.clone()),
        Transform::from_translation(s.pos.with_y(6.8)).with_rotation(facing),
    ));
}

/// `T`: from the circuit to the proving ground and back.
pub fn switch_ground(
    keys: Res<ButtonInput<KeyCode>>,
    circuit: Res<Circuit>,
    mut cars: Query<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut CarState, &mut LapTimer), With<Player>>,
) {
    if !keys.just_pressed(KeyCode::KeyT) {
        return;
    }
    for (mut pos, mut rot, mut lin, mut ang, mut state, mut timer) in &mut cars {
        let to = if timer.at.is_some() { Transform::from_xyz(0.0, 0.8, 0.0) } else { circuit.grid() };
        pos.0 = to.translation;
        rot.0 = to.rotation;
        lin.0 = Vec3::ZERO;
        ang.0 = Vec3::ZERO;
        *state = CarState::default();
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
    fn nearest_finds_the_road() {
        let circuit = Circuit::build();
        let sample = circuit.samples[500];
        let (i, d) = circuit.nearest(sample.pos + sample.right * 3.0, None);
        assert!((i as isize - 500).abs() <= 1 && (d - 3.0).abs() < 0.5);
    }
}
