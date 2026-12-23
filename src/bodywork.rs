//! The car's looks: a coupé whose body is one smooth surface over a few
//! curves (how wide, how high, along its length), with everything on it
//! (lamps, seams, vents) laid out on that same surface; and its wheels.
//!
//! Heights here are above the road with the car at rest; `Car` puts them
//! into the car's own frame.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    car::{CarSpec, CarState},
    controls::Player,
    shapes::{Shape, srgb},
    sky::Mood,
    textures,
};

/// What colour a car is; red without one.
#[derive(Component, Clone, Copy)]
pub struct Livery {
    pub paint: Color,
    /// Two stripes over the car, if any.
    pub stripes: Option<Color>,
    /// See-through: a recorded lap, not a car.
    pub ghost: bool,
}

impl Default for Livery {
    fn default() -> Self {
        Self { paint: Color::srgb(0.60, 0.012, 0.018), stripes: None, ghost: false }
    }
}

/// The car's body, without the wheels: leans on a pivot of its own.
#[derive(Component)]
pub struct BodyLook;

/// A wheel: turns and steers. A hub (brake disc and caliper) only steers.
#[derive(Component)]
pub struct WheelLook {
    index: usize,
    turns: bool,
}

/// The soft dark under a car, where the sky doesn't reach.
#[derive(Component)]
pub struct Underneath;

/// This car's rear lamps, brighter under braking.
#[derive(Component)]
pub struct Lamps(Handle<StandardMaterial>);

pub struct BodyworkPlugin;

impl Plugin for BodyworkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (dress_cars, brake_lamps, underneath, headlights))
            .add_systems(PostUpdate, (place_wheels, lay_shade).before(TransformSystems::Propagate));
    }
}

/// The beams on the road ahead of the player's car, when it is not day.
#[derive(Component)]
struct Beam;

fn headlights(
    mut commands: Commands,
    mood: Res<Mood>,
    cars: Query<Entity, With<Player>>,
    mut beams: Query<(&ChildOf, &mut SpotLight), With<Beam>>,
) {
    let lumens = match *mood {
        Mood::Afternoon => 0.0,
        Mood::Sunset => 9_000_000.0,
        Mood::Rain => 5_000_000.0,
    };
    for (_, mut light) in &mut beams {
        if light.intensity != lumens {
            light.intensity = lumens;
        }
    }
    for car in &cars {
        if beams.iter().any(|(parent, _)| parent.0 == car) {
            continue;
        }
        for side in [-1.0f32, 1.0] {
            let at = Transform::from_xyz(side * 0.66, 0.05, -2.25).looking_to(Vec3::new(side * 0.05, -0.042, -1.0), Vec3::Y);
            let light = SpotLight { color: Color::srgb(1.0, 0.96, 0.88), intensity: lumens, range: 60.0, outer_angle: 0.24, inner_angle: 0.0, shadow_maps_enabled: false, ..default() };
            commands.spawn((Beam, light, at, ChildOf(car)));
        }
    }
}

/// A smooth curve through points, level beyond its ends.
fn curve(keys: &[(f32, f32)], x: f32) -> f32 {
    let n = keys.len();
    let i = keys.partition_point(|k| k.0 <= x).clamp(1, n - 1);
    let (a, b) = (keys[i - 1], keys[i]);
    let slope = |i: usize| {
        if i == 0 || i == n - 1 {
            return 0.0;
        }
        (keys[i + 1].1 - keys[i - 1].1) / (keys[i + 1].0 - keys[i - 1].0)
    };
    let w = b.0 - a.0;
    let t = ((x - a.0) / w).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    a.1 * (2.0 * t3 - 3.0 * t2 + 1.0) + slope(i - 1) * w * (t3 - 2.0 * t2 + t) + b.1 * (3.0 * t2 - 2.0 * t3) + slope(i) * w * (t3 - t2)
}

/// A smooth curve through points in the plane, `k` counting them.
fn through(points: &[Vec2], k: f32) -> Vec2 {
    let n = points.len() as i32;
    let i = (k.floor() as i32).clamp(0, n - 2);
    let t = k - i as f32;
    // Past the last point is the other side of the car: mirrored.
    let at = |j: i32| {
        if j < 0 {
            2.0 * points[0] - points[1]
        } else if j >= n {
            points[(2 * n - 2 - j) as usize] * Vec2::new(-1.0, 1.0)
        } else {
            points[j as usize]
        }
    };
    let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
    0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - 3.0 * c + d - a) * t * t * t)
}

const WIDE: &[(f32, f32)] =
    &[(-2.2, 0.66), (-2.12, 0.78), (-1.95, 0.865), (-1.6, 0.915), (-1.25, 0.94), (-0.7, 0.90), (0.1, 0.88), (0.8, 0.915), (1.35, 0.965), (1.8, 0.94), (2.08, 0.88), (2.2, 0.83)];
const SHOULDER: &[(f32, f32)] =
    &[(-2.2, 0.50), (-2.05, 0.60), (-1.7, 0.735), (-1.25, 0.825), (-0.7, 0.845), (0.1, 0.865), (0.8, 0.925), (1.35, 0.985), (1.8, 0.985), (2.08, 0.985), (2.2, 0.955)];
const MIDDLE: &[(f32, f32)] =
    &[(-2.2, 0.49), (-2.05, 0.585), (-1.7, 0.685), (-1.25, 0.765), (-0.7, 0.845), (0.1, 0.88), (0.8, 0.91), (1.35, 0.935), (1.8, 0.95), (2.08, 0.99), (2.2, 0.965)];
const SILL: &[(f32, f32)] = &[(-2.2, 0.25), (-2.05, 0.17), (-1.6, 0.155), (0.0, 0.165), (1.6, 0.18), (2.0, 0.25), (2.2, 0.38)];
const ROOF: &[(f32, f32)] = &[(-0.9, 0.80), (-0.5, 1.02), (-0.12, 1.185), (0.25, 1.24), (0.6, 1.235), (1.05, 1.155), (1.45, 1.035), (1.85, 0.90)];
const CABIN: &[(f32, f32)] = &[(-0.9, 0.72), (-0.4, 0.765), (0.2, 0.785), (0.8, 0.765), (1.25, 0.70), (1.85, 0.52)];

const ARCH: f32 = 0.405;

/// The wheels' places, for the surface to make room for them.
struct Car {
    front: f32,
    rear: f32,
    radius: f32,
    /// The road's height in the car's frame.
    road: f32,
}

impl Car {
    fn new(spec: &CarSpec) -> Self {
        Self { front: spec.mount(0).z, rear: spec.mount(2).z, radius: spec.wheel_radius, road: spec.mount(0).y - spec.wheel_radius }
    }

    /// The body's lower edge, cut out over the wheels.
    fn sill(&self, z: f32) -> f32 {
        let mut y = curve(SILL, z);
        for wheel in [self.front, self.rear] {
            let d = z - wheel;
            if d.abs() < ARCH {
                y = y.max(self.radius + (ARCH * ARCH - d * d).sqrt());
            }
        }
        y
    }

    /// The body's surface on the right side: `z` along it, `k` from its
    /// lower edge (0) over the shoulder (5) to the middle of the top (7).
    fn body(&self, z: f32, k: f32) -> Vec3 {
        self.whole(z, self.above_arch(z, k))
    }

    /// Over a wheel the surface starts higher up: where `k` is on the
    /// whole one.
    fn above_arch(&self, z: f32, k: f32) -> f32 {
        let edge = self.sill(z) + self.road;
        if edge <= curve(SILL, z) + self.road + 1e-4 {
            return k;
        }
        let (mut low, mut high) = (0.0, 4.9);
        for _ in 0..18 {
            let mid = (low + high) / 2.0;
            if self.whole(z, mid).y < edge { low = mid } else { high = mid }
        }
        low + (7.0 - low) * k / 7.0
    }

    /// Which way the body faces there: as if it weren't cut out.
    fn body_normal(&self, z: f32, k: f32) -> Vec3 {
        let k = self.above_arch(z, k);
        slope(&|z, k| self.whole(z, k), z, k, 7.0)
    }

    /// The body before the wheel arches are cut out of it.
    fn whole(&self, z: f32, k: f32) -> Vec3 {
        let (w, sill, shoulder, middle) = (curve(WIDE, z), curve(SILL, z), curve(SHOULDER, z), curve(MIDDLE, z));
        let h = shoulder - sill;
        // A waist: the flank hollows between the wheels.
        let waist = 0.03 * (1.0 - ((z - 0.05) / 0.85).powi(2)).max(0.0);
        let points = [
            Vec2::new(w - 0.035, sill),
            Vec2::new(w - 0.006, sill + 0.10 * h),
            Vec2::new(w - 0.012 - waist, sill + 0.40 * h),
            Vec2::new(w, sill + 0.70 * h),
            Vec2::new(w - 0.028, sill + 0.92 * h),
            Vec2::new(w - 0.12, shoulder + 0.004),
            Vec2::new(w * 0.52, shoulder + (middle - shoulder) * 0.72 + 0.008),
            Vec2::new(0.0, middle),
        ];
        let p = through(&points, k);
        Vec3::new(p.x.max(0.0), p.y + self.road, z)
    }

    /// The cabin's surface likewise: `k` from its foot (0) over the roof's
    /// edge (2) to its middle (5).
    fn cabin(&self, z: f32, k: f32) -> Vec3 {
        let roof = curve(ROOF, z);
        let foot = 0.5 * (curve(SHOULDER, z) + curve(MIDDLE, z)) - 0.03;
        let h = (roof - foot).max(0.0);
        let round = (h / 0.3).min(1.0);
        let low = curve(CABIN, z);
        let high = low - 0.19 * round;
        let points = [
            Vec2::new(low, foot),
            Vec2::new((low + high) / 2.0 + 0.022 * round, foot + 0.52 * h),
            Vec2::new(high + 0.012, roof - 0.062 * round),
            Vec2::new(high - 0.085, roof - 0.016 * round),
            Vec2::new(high * 0.5, roof - 0.003),
            Vec2::new(0.0, roof),
        ];
        let p = through(&points, k);
        Vec3::new(p.x.max(0.0), p.y + self.road, z)
    }
}

/// The outward direction of a surface that runs from `k` 0 to `last`.
fn slope(surface: &dyn Fn(f32, f32) -> Vec3, z: f32, k: f32, last: f32) -> Vec3 {
    const E: f32 = 0.004;
    let dz = surface(z + E, k) - surface(z - E, k);
    let dk = surface(z, (k + 0.02).min(last)) - surface(z, (k - 0.02).max(0.0));
    dk.cross(dz).normalize_or(Vec3::Y)
}

type Along<'a> = &'a dyn Fn(f32, f32) -> Vec3;

/// Part of a surface (its points and which way it faces) on both sides of
/// the car: `zs` along by `ks` up, lifted off by `lift`, where `wanted`.
fn panel(shape: &mut Shape, (surface, normal): (Along, Along), zs: &[f32], ks: &[f32], lift: f32, color: Vec3, wanted: &dyn Fn(f32, f32) -> bool) {
    for side in [1.0f32, -1.0] {
        let flip = Vec3::new(side, 1.0, 1.0);
        let first = shape.positions.len() as u32;
        for &z in zs {
            for &k in ks {
                let n = normal(z, k);
                shape.vertex((surface(z, k) + n * lift) * flip, n * flip, color, Vec2::new(z, k));
            }
        }
        let w = ks.len() as u32;
        for i in 0..zs.len() - 1 {
            for j in 0..ks.len() - 1 {
                if !wanted((zs[i] + zs[i + 1]) / 2.0, (ks[j] + ks[j + 1]) / 2.0) {
                    continue;
                }
                let a = first + i as u32 * w + j as u32;
                let b = a + w;
                if side > 0.0 {
                    shape.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
                } else {
                    shape.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
                }
            }
        }
    }
}

/// `n` steps from `a` to `b`.
fn steps(a: f32, b: f32, n: usize) -> Vec<f32> {
    (0..=n).map(|i| a + (b - a) * i as f32 / n as f32).collect()
}

fn always(_: f32, _: f32) -> bool {
    true
}

/// The body's meshes, one per material.
struct Parts {
    paint: Shape,
    glass: Shape,
    trim: Shape,
    head: Shape,
    tail: Shape,
    /// What lies in the dark: the wheel wells and the floor.
    void: Shape,
}

fn body(spec: &CarSpec, stripes: Option<Vec3>) -> Parts {
    let car = Car::new(spec);
    let surface: (Along, Along) = (&|z, k| car.body(z, k), &|z, k| car.body_normal(z, k));
    let cabin: (Along, Along) = (&|z, k| car.cabin(z, k), &|z, k| slope(&|z, k| car.cabin(z, k), z, k, 5.0));
    let mut paint = Shape::default();
    let (mut glass, mut trim, mut head, mut tail, mut void) = (Shape::default(), Shape::default(), Shape::default(), Shape::default(), Shape::default());
    let (black, dark) = (srgb(0.03, 0.03, 0.035), srgb(0.07, 0.07, 0.08));

    // Stations along the car, close together round the wheel arches.
    let mut zs = steps(-2.2, 2.2, 56);
    zs.extend(steps(-2.2, -2.0, 6));
    zs.extend(steps(2.0, 2.2, 6));
    for wheel in [car.front, car.rear] {
        zs.retain(|z| (z - wheel).abs() > ARCH + 0.03);
        for a in steps(0.0, PI, 22) {
            zs.push(wheel - ARCH * a.cos());
        }
        zs.extend([wheel - ARCH - 0.002, wheel + ARCH + 0.002]);
    }
    zs.sort_by(f32::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let ks = steps(0.0, 7.0, 35);
    panel(&mut paint, surface, &zs, &ks, 0.0, Vec3::ONE, &always);

    // The ends: flat faces closing the nose and the tail.
    for (z, facing) in [(-2.2f32, -1.0f32), (2.2, 1.0)] {
        let middle = Vec3::new(0.0, (car.body(z, 0.0).y + car.body(z, 7.0).y) / 2.0, z);
        let ring: Vec<Vec3> = ks.iter().map(|&k| car.body(z, k)).chain(ks.iter().rev().map(|&k| car.body(z, k) * Vec3::new(-1.0, 1.0, 1.0))).collect();
        let normal = Vec3::Z * facing;
        let hub = paint.vertex(middle, normal, Vec3::ONE, Vec2::ZERO);
        let first = paint.positions.len() as u32;
        for p in &ring {
            paint.vertex(*p, normal, Vec3::ONE, Vec2::ZERO);
        }
        let n = ring.len() as u32;
        for i in 0..n {
            let (a, b) = (first + i, first + (i + 1) % n);
            paint.indices.extend(if facing > 0.0 { [hub, a, b] } else { [hub, b, a] });
        }
    }

    // The cabin: glass where there are windows, black round them.
    let mut cz = steps(-0.9, 1.85, 44);
    cz.extend([-0.62, -0.14, -0.08, 0.40, 0.47, 0.98, 1.06, 1.52]);
    cz.sort_by(f32::total_cmp);
    let mut ck = steps(0.0, 5.0, 25);
    ck.extend([0.22, 1.75, 2.3, 2.55]);
    ck.sort_by(f32::total_cmp);
    let screen = |z: f32, k: f32| z < -0.14 && k > 2.3;
    let window = |z: f32, k: f32| z > -0.62 && z < 0.98 && k > 0.22 && k < 1.75 && !(0.40..0.47).contains(&z);
    let back = |z: f32, k: f32| z > 1.06 && z < 1.52 && k > 2.55;
    let rim = |z: f32, k: f32| {
        !(window(z, k) || screen(z, k) || back(z, k))
            && ((z > -0.66 && z < 1.0 && k < 1.82 && z < 0.5) || (-0.14..-0.08).contains(&z) && k > 2.3 || (0.98..1.06).contains(&z) && k > 2.55)
    };
    panel(&mut glass, cabin, &cz, &ck, 0.0, Vec3::ONE, &|z, k| screen(z, k) || window(z, k) || back(z, k));
    panel(&mut trim, cabin, &cz, &ck, 0.0, black, &rim);
    panel(&mut paint, cabin, &cz, &ck, 0.0, Vec3::ONE, &|z, k| !(screen(z, k) || window(z, k) || back(z, k) || rim(z, k)));

    // Lines and openings on the body.
    // Drawn on the uncut body, so they don't bend round the arches.
    let whole: (Along, Along) = (&|z, k| car.whole(z, k), &|z, k| slope(&|z, k| car.whole(z, k), z, k, 7.0));
    let mut mark = |z: (f32, f32), k: (f32, f32), color: Vec3| {
        // Bent where the body's own faces bend, so they never cut into it.
        let bends = |all: &[f32], (a, b): (f32, f32)| -> Vec<f32> {
            [a].into_iter().chain(all.iter().copied().filter(|v| *v > a + 1e-3 && *v < b - 1e-3)).chain([b]).collect()
        };
        panel(&mut trim, whole, &bends(&zs, z), &bends(&ks, k), 0.004, color, &always);
    };
    for z in [-0.60, 0.56] {
        mark((z, z + 0.012), (0.7, 5.4), black);
    }
    mark((-0.60, 0.572), (0.66, 0.76), black);
    mark((0.36, 0.52), (3.75, 3.95), dark);
    // Skirts, bumper lips, the vent behind the door and one behind the front wheel.
    let (front, rear) = (car.front, car.rear);
    mark((front + ARCH + 0.02, rear - ARCH - 0.02), (0.0, 0.62), dark);
    mark((-2.19, front - ARCH - 0.02), (0.0, 0.8), dark);
    mark((rear + ARCH + 0.02, 2.19), (0.0, 0.9), dark);
    for k in [2.35, 2.70, 3.05] {
        mark((0.68, 0.86), (k, k + 0.22), black);
    }
    mark((front + ARCH + 0.05, front + ARCH + 0.13), (1.6, 3.3), black);
    // Bonnet: its edges, and two outlets.
    mark((-1.92, -0.92), (5.60, 5.66), black);
    for z in [-1.42, -1.34, -1.26] {
        mark((z, z + 0.045), (6.05, 6.5), black);
    }
    // Boot lid.
    mark((1.80, 1.818), (5.5, 7.0), black);

    // Lamps: dark housings with light in them.
    mark((-2.10, -1.76), (3.75, 5.05), black);
    panel(&mut head, surface, &steps(-2.07, -1.84, 6), &steps(4.45, 4.78, 3), 0.007, Vec3::ONE, &always);
    panel(&mut head, surface, &steps(-2.09, -2.045, 3), &steps(3.95, 4.7, 5), 0.007, Vec3::ONE, &always);
    let face = |shape: &mut Shape, z: f32, x: (f32, f32), y: (f32, f32), color: Vec3| {
        let (y0, y1) = (y.0 + car.road, y.1 + car.road);
        let (x0, x1) = if z > 0.0 { x } else { (x.1, x.0) };
        shape.quad([Vec3::new(x0, y0, z), Vec3::new(x1, y0, z), Vec3::new(x1, y1, z), Vec3::new(x0, y1, z)], color);
    };
    // The nose: a wide grille between two intakes.
    face(&mut trim, -2.203, (-0.40, 0.40), (0.275, 0.415), black);
    for side in [-1.0f32, 1.0] {
        face(&mut trim, -2.203, ((side * 0.44).min(side * 0.60), (side * 0.44).max(side * 0.60)), (0.275, 0.385), black);
    }
    for y in [0.31, 0.345, 0.38] {
        face(&mut trim, -2.205, (-0.40, 0.40), (y, y + 0.006), srgb(0.30, 0.30, 0.32));
    }
    // The tail: a dark band with one long lamp, the plate, the diffuser.
    face(&mut trim, 2.203, (-0.76, 0.76), (0.745, 0.895), black);
    face(&mut tail, 2.206, (-0.73, 0.73), (0.855, 0.875), Vec3::ONE);
    for side in [-1.0f32, 1.0] {
        for (y0, y1, x0) in [(0.835, 0.855, 0.42), (0.765, 0.785, 0.48), (0.785, 0.835, 0.70)] {
            let (a, b) = (side * x0, side * 0.73);
            face(&mut tail, 2.206, (a.min(b), a.max(b)), (y0, y1), Vec3::ONE);
        }
    }
    face(&mut trim, 2.203, (-0.805, 0.805), (0.374, 0.565), dark);
    face(&mut trim, 2.206, (-0.26, 0.26), (0.60, 0.70), srgb(0.88, 0.88, 0.86));
    trim.text(Transform::from_xyz(0.0, 0.65 + car.road, 2.208), "FG-H 19", 0.065, black);
    face(&mut trim, 2.206, (-0.50, 0.50), (0.40, 0.50), black);
    for x in [-0.44, -0.22, 0.0, 0.22, 0.44] {
        trim.cuboid(Transform::from_xyz(x, 0.40 + car.road, 2.10), Vec3::new(0.014, 0.17, 0.26), dark);
    }
    for side in [-1.0f32, 1.0] {
        let pipe = Transform::from_xyz(side * 0.57, 0.455 + car.road, 2.10).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
        trim.round(pipe, 0.052, 0.055, 0.15, 14, srgb(0.50, 0.50, 0.52));
        trim.round(pipe * Transform::from_xyz(0.0, 0.004, 0.0), 0.040, 0.043, 0.15, 14, black);
        // Mirrors.
        let at = Vec3::new(side * 0.93, 0.955 + car.road, -0.42);
        let turn = Quat::from_rotation_y(side * 0.2);
        paint.egg(Transform::from_translation(at).with_rotation(turn), Vec3::new(0.105, 0.062, 0.075), Vec3::ONE);
        glass.cuboid(Transform::from_translation(at + turn * Vec3::Z * 0.052).with_rotation(turn), Vec3::new(0.145, 0.078, 0.02), Vec3::ONE);
        trim.cuboid(Transform::from_xyz(side * 0.82, 0.91 + car.road, -0.42), Vec3::new(0.12, 0.03, 0.05), black);
    }
    // A small wing lip on the tail, and a splitter under the nose.
    trim.cuboid(Transform::from_xyz(0.0, 1.0 + car.road, 2.13).with_rotation(Quat::from_rotation_x(-0.28)), Vec3::new(1.46, 0.014, 0.15), black);
    trim.cuboid(Transform::from_xyz(0.0, 0.165 + car.road, -2.04), Vec3::new(1.46, 0.02, 0.36), black);
    // The floor, and the wheel wells' insides.
    void.cuboid(Transform::from_xyz(0.0, 0.36 + car.road, 0.0), Vec3::new(1.22, 0.38, 3.9), black);
    for wheel in [front, rear] {
        for side in [-1.0f32, 1.0] {
            // Seen from the wheel: an arc from the floor over the top.
            let rim: Vec<Vec2> = [Vec2::new(-ARCH, 0.17)]
                .into_iter()
                .chain(steps(0.0, PI, 14).into_iter().map(|a| Vec2::new(-a.cos(), a.sin()) * (ARCH + 0.003) + Vec2::Y * car.radius))
                .chain([Vec2::new(ARCH, 0.17)])
                .collect();
            for pair in rim.windows(2) {
                let p = |v: Vec2, x: f32| Vec3::new(side * x, v.y + car.road, wheel + v.x);
                let quad = [p(pair[0], 0.55), p(pair[1], 0.55), p(pair[1], 0.915), p(pair[0], 0.915)];
                void.quad(if side > 0.0 { [quad[3], quad[2], quad[1], quad[0]] } else { quad }, black);
            }
            // And the wall behind it.
            let wall = |z: f32, y: f32| Vec3::new(side * 0.6, y + car.road, wheel + z);
            let quad = [wall(-ARCH, 0.17), wall(ARCH, 0.17), wall(ARCH, 0.74), wall(-ARCH, 0.74)];
            void.quad(if side > 0.0 { [quad[1], quad[0], quad[3], quad[2]] } else { quad }, black);
        }
    }

    if let Some(color) = stripes {
        // Painted on, over the bonnet, the roof and the boot.
        let mut stripe = |surface: (Along, Along), z: (f32, f32), k: (f32, f32)| {
            panel(&mut trim, surface, &steps(z.0, z.1, 30), &steps(k.0, k.1, 3), 0.002, color, &always);
        };
        stripe(surface, (-2.19, -0.80), (6.62, 6.9));
        stripe(surface, (1.66, 2.19), (6.62, 6.9));
        stripe(cabin, (-0.08, 0.98), (4.3, 4.8));
    }
    Parts { paint, glass, trim, head, tail, void }
}

/// Turned on the wheel's axle: a profile of (radius, how far out), smooth.
fn turned(shape: &mut Shape, profile: &[(f32, f32)], out: f32, sides: u32, color: Vec3) {
    let first = shape.positions.len() as u32;
    let n = profile.len();
    for s in 0..=sides {
        let a = TAU * s as f32 / sides as f32;
        let spoke = Vec3::new(0.0, a.cos(), a.sin());
        for i in 0..n {
            let (p, q) = (profile[i.saturating_sub(1)], profile[(i + 1).min(n - 1)]);
            let (dr, dx) = (q.0 - p.0, q.1 - p.1);
            let normal = (spoke * -dx + Vec3::X * out * dr).normalize_or(spoke);
            shape.vertex(spoke * profile[i].0 + Vec3::X * out * profile[i].1, normal, color, Vec2::ZERO);
        }
    }
    for s in 0..sides {
        for i in 0..n as u32 - 1 {
            let a = first + s * n as u32 + i;
            let b = a + n as u32;
            let quad = if out > 0.0 { [a, a + 1, b, a + 1, b + 1, b] } else { [a, b, a + 1, a + 1, b, b + 1] };
            shape.indices.extend(quad);
        }
    }
}

/// A tyre and its rim, facing `out` (+1 right); and the hub behind it.
fn wheel(radius: f32, out: f32) -> (Shape, Shape, Shape) {
    let f = radius / 0.34;
    let scaled = |p: &[(f32, f32)]| p.iter().map(|&(r, x)| (r * f, x)).collect::<Vec<_>>();
    let (mut tyre, mut rim, mut hub) = (Shape::default(), Shape::default(), Shape::default());
    // Profiles run from the outside in, to be seen from around.
    let rubber = srgb(0.085, 0.085, 0.09);
    let tread = scaled(&[
        (0.225, 0.125), (0.245, 0.136), (0.275, 0.142), (0.305, 0.138), (0.328, 0.122), (0.338, 0.095), (0.34, 0.04),
        (0.34, -0.04), (0.338, -0.095), (0.328, -0.122), (0.305, -0.138), (0.275, -0.142), (0.225, -0.125),
    ]);
    turned(&mut tyre, &tread, out, 40, rubber);
    // Grooves round the tread.
    for x in [-0.05, 0.0, 0.05] {
        turned(&mut tyre, &[(0.3408 * f, x + 0.006), (0.3408 * f, x - 0.006)], out, 40, srgb(0.02, 0.02, 0.02));
    }
    let metal = Vec3::ONE;
    let mut barrel = scaled(&[(0.236, 0.131), (0.229, 0.135), (0.217, 0.120), (0.208, 0.09), (0.205, -0.11)]);
    turned(&mut rim, &barrel, out, 40, metal * 0.45);
    // Its inside, seen from outside the car.
    barrel.reverse();
    turned(&mut rim, &barrel, out, 40, metal * 0.8);
    for s in 0..5 {
        for pair in [-1.0f32, 1.0] {
            let a = TAU * s as f32 / 5.0;
            let turn = Quat::from_rotation_x(a + pair * 0.17);
            let at = |r: f32, x: f32, w: f32| turn * Vec3::new(out * x, r * f, w * f);
            // Broad at the hub, dished in, a chamfer either side.
            let (r0, r1, w0, w1) = (0.035, 0.218, 0.021, 0.015);
            let (x0, x1, back) = (0.072, 0.112, 0.035);
            let mut face = |c: [Vec3; 4], color: Vec3| {
                let c = if out > 0.0 { c } else { [c[1], c[0], c[3], c[2]] };
                rim.quad(c, color);
            };
            face([at(r0, x0, w0), at(r0, x0, -w0), at(r1, x1, -w1), at(r1, x1, w1)], metal);
            face([at(r0, x0 - back, w0 * 1.5), at(r0, x0, w0), at(r1, x1, w1), at(r1, x1 - back, w1 * 1.5)], metal * 0.7);
            face([at(r0, x0, -w0), at(r0, x0 - back, -w0 * 1.5), at(r1, x1 - back, -w1 * 1.5), at(r1, x1, -w1)], metal * 0.7);
        }
    }
    let axle = Quat::from_rotation_z(-out * FRAC_PI_2);
    rim.round(Transform::from_xyz(out * 0.03, 0.0, 0.0).with_rotation(axle), 0.058 * f, 0.046 * f, 0.055, 16, metal * 0.85);
    // Disc and caliper.
    hub.round(Transform::from_xyz(out * 0.005, 0.0, 0.0).with_rotation(axle), 0.17 * f, 0.17 * f, 0.022, 28, srgb(0.42, 0.42, 0.44));
    hub.round(Transform::from_xyz(out * 0.005, 0.0, 0.0).with_rotation(axle), 0.085 * f, 0.085 * f, 0.03, 16, srgb(0.10, 0.10, 0.11));
    for k in -1..=1 {
        let a = -FRAC_PI_2 + 0.32 * k as f32;
        let at = Transform::from_rotation(Quat::from_rotation_x(a)) * Transform::from_xyz(out * 0.017, 0.148 * f, 0.0);
        hub.cuboid(at, Vec3::new(0.075, 0.06 * f, 0.052 * f), srgb(0.95, 0.70, 0.05));
    }
    (tyre, rim, hub)
}

fn dress_cars(
    mut commands: Commands,
    cars: Query<(Entity, &CarSpec, Option<&Livery>), Or<(Added<CarState>, Changed<Livery>)>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, spec, livery) in &cars {
        let livery = livery.copied().unwrap_or_default();
        // A new coat: start over.
        commands.entity(entity).despawn_related::<Children>();
        let linear = |c: Color| {
            let c = c.to_linear();
            Vec3::new(c.red, c.green, c.blue)
        };
        let parts = body(spec, livery.stripes.map(linear));
        let paint = materials.add(StandardMaterial {
            base_color: livery.paint,
            perceptual_roughness: 0.5,
            metallic: 0.3,
            clearcoat: 1.0,
            clearcoat_perceptual_roughness: 0.06,
            ..default()
        });
        let glass = materials.add(StandardMaterial { base_color: Color::srgb(0.03, 0.04, 0.05), perceptual_roughness: 0.04, reflectance: 0.75, ..default() });
        let trim = materials.add(StandardMaterial { perceptual_roughness: 0.55, reflectance: 0.4, ..default() });
        let head = materials.add(StandardMaterial { emissive: LinearRgba::rgb(7.0, 7.4, 8.0), ..default() });
        let tail = materials.add(StandardMaterial { base_color: Color::srgb(0.4, 0.0, 0.0), emissive: LinearRgba::rgb(3.0, 0.04, 0.02), ..default() });
        let void = materials.add(StandardMaterial { base_color: Color::BLACK, perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
        let rubber = materials.add(StandardMaterial { perceptual_roughness: 0.85, reflectance: 0.3, ..default() });
        let metal = materials.add(StandardMaterial { base_color: Color::srgb(0.62, 0.63, 0.65), metallic: 0.85, perceptual_roughness: 0.32, ..default() });
        let shade = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            base_color_texture: Some(images.add(shade_texture())),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 60.0,
            ..default()
        });
        if livery.ghost {
            for handle in [&paint, &glass, &trim, &head, &tail, &void, &rubber, &metal] {
                if let Some(mut material) = materials.get_mut(handle) {
                    material.base_color = livery.paint.with_alpha(0.22);
                    material.emissive = LinearRgba::rgb(0.02, 0.08, 0.12);
                    material.alpha_mode = AlphaMode::Blend;
                }
            }
        }
        commands.entity(entity).insert((Visibility::default(), Lamps(tail.clone()))).with_children(|car| {
            car.spawn((BodyLook, Transform::default(), Visibility::default())).with_children(|look| {
                for (shape, material) in [(parts.paint, paint), (parts.glass, glass), (parts.trim, trim.clone()), (parts.head, head), (parts.tail, tail), (parts.void, void)] {
                    look.spawn((Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material)));
                }
            });
            let road = spec.mount(0).y - spec.wheel_radius;
            if !livery.ghost {
                car.spawn((
                Underneath,
                Mesh3d(meshes.add(Plane3d::default().mesh().size(2.5, 5.1))),
                MeshMaterial3d(shade),
                NotShadowCaster,
                Transform::from_xyz(0.0, road + 0.03, 0.0),
                ));
            }
            for index in 0..4 {
                let out = if index % 2 == 0 { -1.0 } else { 1.0 };
                let (tyre, rim, hub) = wheel(spec.wheel_radius, out);
                let at = Transform::from_translation(spec.mount(index));
                car.spawn((WheelLook { index, turns: true }, at, Visibility::default())).with_children(|look| {
                    look.spawn((Mesh3d(meshes.add(tyre.mesh())), MeshMaterial3d(rubber.clone())));
                    look.spawn((Mesh3d(meshes.add(rim.mesh())), MeshMaterial3d(metal.clone())));
                });
                car.spawn((WheelLook { index, turns: false }, at, Visibility::default())).with_child((Mesh3d(meshes.add(hub.mesh())), MeshMaterial3d(trim.clone())));
            }
        });
    }
}

/// Dark in the middle, nothing at the edges.
fn shade_texture() -> Image {
    textures::tiling(64, true, |x, y| {
        let edge = |t: usize, soft: f32| {
            let d = 1.0 - ((t as f32 + 0.5) / 32.0 - 1.0).abs();
            let s = (d / soft).min(1.0);
            s * s * (3.0 - 2.0 * s)
        };
        [1.0, 1.0, 1.0, 0.80 * edge(x, 0.42) * edge(y, 0.24)]
    })
}

pub fn place_wheels(cars: Query<(&CarSpec, &CarState, &Children)>, mut wheels: Query<(&WheelLook, &mut Transform)>) {
    for (spec, state, children) in &cars {
        for child in children.iter() {
            let Ok((look, mut transform)) = wheels.get_mut(child) else { continue };
            let wheel = &state.wheels[look.index];
            transform.translation = spec.mount(look.index) + Vec3::Y * wheel.compression;
            transform.rotation = Quat::from_rotation_y(-wheel.steer);
            if look.turns {
                transform.rotation *= Quat::from_rotation_x(-wheel.spin);
            }
        }
    }
}

/// The shade lies on the road, wherever the body leans: on the plane
/// through the four tyres' feet.
fn lay_shade(cars: Query<(&CarState, &Children)>, mut shades: Query<&mut Transform, With<Underneath>>) {
    for (state, children) in &cars {
        if state.wheels.iter().any(|w| !w.grounded) {
            continue;
        }
        let [fl, fr, rl, rr] = [0, 1, 2, 3].map(|i| state.wheels[i].contact);
        let right = (fr + rr - fl - rl).normalize_or(Vec3::X);
        let back = (rl + rr - fl - fr).normalize_or(Vec3::Z);
        let up = back.cross(right).normalize_or(Vec3::Y);
        let feet = (fl + fr + rl + rr) / 4.0;
        for child in children.iter() {
            if let Ok(mut shade) = shades.get_mut(child) {
                // Under the body's middle, not the wheels'.
                shade.translation = feet - back * (feet.z / back.z.max(0.5)) + up * 0.02;
                shade.rotation = Quat::from_mat3(&Mat3::from_cols(up.cross(back), up, back));
            }
        }
    }
}

/// The shade belongs to the road: gone when the car leaves it.
fn underneath(cars: Query<(&CarState, &Children)>, mut shades: Query<&mut Visibility, With<Underneath>>) {
    for (state, children) in &cars {
        let down = state.wheels.iter().filter(|w| w.grounded).count() >= 3;
        for child in children.iter() {
            if let Ok(mut visible) = shades.get_mut(child) {
                visible.set_if_neq(if down { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
}

fn brake_lamps(cars: Query<(&CarState, &Lamps)>, mut materials: ResMut<Assets<StandardMaterial>>) {
    for (state, lamps) in &cars {
        let glow = if state.brake > 0.05 { 16.0 } else { 3.0 };
        let on = materials.get(&lamps.0).is_some_and(|m| m.emissive.red == glow);
        if !on && let Some(mut material) = materials.get_mut(&lamps.0) {
            material.emissive = LinearRgba::rgb(glow, 0.013 * glow, 0.007 * glow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_clears_its_wheels_and_the_road() {
        let spec = CarSpec::default();
        let car = Car::new(&spec);
        for z in steps(-2.2, 2.2, 200) {
            assert!(car.body(z, 0.0).y - car.road > 0.1, "sill at {z}");
            for wheel in [car.front, car.rear] {
                let d = (z - wheel).abs();
                if d < spec.wheel_radius {
                    let top = spec.wheel_radius + (spec.wheel_radius.powi(2) - d * d).sqrt();
                    assert!(car.sill(z) > top, "the arch at {z} cuts the tyre");
                }
            }
        }
    }
}
