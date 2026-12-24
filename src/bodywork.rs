//! The car's looks: a coupé whose body is one smooth surface over a few
//! curves (how wide, how high, along its length), with everything on it
//! (lamps, seams, windows) painted in one picture, see `skin`; and its wheels.
//!
//! Heights here are above the road with the car at rest; `Car` puts them
//! into the car's own frame.

use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, PI, TAU},
    sync::Arc,
};

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    car::{CarInput, CarSpec, CarState},
    controls::Player,
    damage::Damage,
    shapes::{Shape, srgb},
    skin::{self, Patch, Skin, Wheels},
    weather::Weather,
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
pub struct Underneath {
    /// How much of the car is on the ground, lately.
    down: f32,
}

/// This car's rear lamps, brighter under braking.
#[derive(Component)]
pub struct Lamps(Handle<StandardMaterial>);

pub struct BodyworkPlugin;

impl Plugin for BodyworkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, ((dress_cars, crumple).chain(), brake_lamps, underneath, headlights, spokes_blur))
            .add_systems(PostUpdate, (place_wheels, lay_shade).before(TransformSystems::Propagate));
    }
}

/// The beams on the road ahead of the player's car, when it is not day: left
/// or right.
#[derive(Component)]
struct Beam(f32);

/// Where the lamps are: x to either side.
const FRONT_LAMP: Vec3 = Vec3::new(0.66, 0.05, -2.1);
const REAR_LAMP: Vec3 = Vec3::new(0.66, 0.18, 2.1);

/// Half of a car's body, as it left the factory.
#[derive(Component)]
struct Shell {
    car: Entity,
    rear: bool,
    shape: Arc<Shape>,
    mesh: Handle<Mesh>,
    /// The damage it shows.
    shown: (u32, usize, bool),
}

fn headlights(
    mut commands: Commands,
    weather: Res<Weather>,
    time: Res<Time>,
    cars: Query<(Entity, &CarInput), With<Player>>,
    damages: Query<&Damage>,
    mut beams: Query<(&ChildOf, &Beam, &mut SpotLight, &mut Visibility)>,
) {
    // Flashed, they are seen by day, too.
    let on = (time.elapsed_secs() * 3.2).fract() < 0.55;
    for (parent, Beam(side), mut light, mut seen) in &mut beams {
        let lumens = if on && cars.get(parent.0).is_ok_and(|(_, input)| input.flash) { weather.beam().max(12_000_000.0) * 2.5 } else { weather.beam() };
        let broken = damages.get(parent.0).is_ok_and(|d| !d.lamp(FRONT_LAMP * Vec3::new(*side, 1.0, 1.0)));
        let lumens = if broken { 0.0 } else { lumens };
        if light.intensity != lumens {
            light.intensity = lumens;
        }
        // One that is out costs nothing.
        seen.set_if_neq(if lumens > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    }
    for (car, _) in &cars {
        if beams.iter().any(|(parent, ..)| parent.0 == car) {
            continue;
        }
        for side in [-1.0f32, 1.0] {
            let at = Transform::from_xyz(side * 0.66, 0.05, -2.25).looking_to(Vec3::new(side * 0.05, -0.042, -1.0), Vec3::Y);
            let light = SpotLight { color: Color::srgb(1.0, 0.96, 0.88), intensity: weather.beam(), range: 60.0, outer_angle: 0.24, inner_angle: 0.0, shadow_maps_enabled: false, ..default() };
            commands.spawn((Beam(side), light, at, ChildOf(car)));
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

/// The same without its small kinks, which reflections would show.
fn soft(keys: &[(f32, f32)], x: f32) -> f32 {
    const H: f32 = 0.05;
    (curve(keys, x - 2.0 * H) + 4.0 * curve(keys, x - H) + 6.0 * curve(keys, x) + 4.0 * curve(keys, x + H) + curve(keys, x + 2.0 * H)) / 16.0
}

/// A smooth curve through points in the plane, `k` counting them.
fn through(points: &[Vec2], k: f32) -> Vec2 {
    let n = points.len() as i32;
    let last = (n - 1) as f32;
    if k > last {
        // Past the last point is the other side of the car: mirrored.
        return through(points, 2.0 * last - k) * Vec2::new(-1.0, 1.0);
    }
    let i = (k.floor() as i32).clamp(0, n - 2);
    let t = k - i as f32;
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

/// And that without its kinks.
fn gently(points: &[Vec2], k: f32) -> Vec2 {
    let h = 0.24f32.min(k / 2.0);
    (through(points, k - 2.0 * h) + through(points, k + 2.0 * h) + 4.0 * (through(points, k - h) + through(points, k + h)) + 6.0 * through(points, k)) / 16.0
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
/// Half the body's length, and how round its edges are at the nose and tail.
const HALF: f32 = 2.2;
const NOSE_ROUND: f32 = 0.075;
const TAIL_ROUND: f32 = 0.085;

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

    /// The body's surface on the right side: `s` along it (as `z`, but on
    /// round the edges at the ends), `k` from its lower edge (0) over the
    /// shoulder (5) to the middle of the top (7).
    fn body(&self, s: f32, k: f32) -> Vec3 {
        bend(self.rounded(s, self.above_arch(s, k)))
    }

    /// Over a wheel the surface starts higher up: where `k` is on the
    /// whole one.
    fn above_arch(&self, z: f32, k: f32) -> f32 {
        let edge = self.sill(z) + self.road;
        if edge <= curve(SILL, z) + self.road + 1e-4 {
            return k;
        }
        let (mut low, mut high) = (0.0, 4.9);
        for _ in 0..14 {
            let mid = (low + high) / 2.0;
            if self.whole(z, mid).y < edge { low = mid } else { high = mid }
        }
        low + (7.0 - low) * k / 7.0
    }

    /// Which way the body faces there: as if it weren't cut out.
    fn body_normal(&self, s: f32, k: f32) -> Vec3 {
        let k = self.above_arch(s, k);
        slope(&|s, k| bend(self.rounded(s, k)), s, k, 7.0)
    }

    /// How far `s` goes at either end.
    fn ends() -> (f32, f32) {
        let end = |r: f32| HALF - r + r * FRAC_PI_2;
        (-end(NOSE_ROUND), end(TAIL_ROUND))
    }

    /// The whole body, its edges at the ends rounded off.
    fn rounded(&self, s: f32, k: f32) -> Vec3 {
        let r = if s < 0.0 { NOSE_ROUND } else { TAIL_ROUND };
        let past = s.abs() - (HALF - r);
        if past <= 0.0 {
            return self.whole(s, k);
        }
        let (sin, cos) = (past / r).min(FRAC_PI_2).sin_cos();
        let z = (HALF - r + r * sin) * s.signum();
        let p = self.whole(z, k);
        let t = self.whole(z, (k + 0.06).min(7.0)) - self.whole(z, (k - 0.06).max(0.0));
        let out = Vec2::new(t.y, -t.x).normalize_or(Vec2::X);
        Vec3::new((p.x - out.x * r * (1.0 - cos)).max(0.0), p.y - out.y * r * (1.0 - cos), z)
    }

    /// The body before the wheel arches are cut out of it.
    fn whole(&self, z: f32, k: f32) -> Vec3 {
        let (w, sill, shoulder, middle) = (soft(WIDE, z), curve(SILL, z), soft(SHOULDER, z), soft(MIDDLE, z));
        let h = shoulder - sill;
        // A waist: the flank hollows between the wheels.
        let waist = 0.034 * (1.0 - ((z - 0.05) / 0.85).powi(2)).max(0.0).powi(2);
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
        let mut p = gently(&points, k);
        // The wings swell round the wheels.
        for wheel in [self.front, self.rear] {
            let off = Vec2::new(z - wheel, p.y - self.radius).length() - ARCH;
            p.x += 0.017 * (-(off / 0.055).powi(2)).exp() * (1.0 - k / 5.0).max(0.0).sqrt();
        }
        Vec3::new(p.x.max(0.0), p.y + self.road, z)
    }

    /// The cabin's surface likewise: `k` from its foot (0) over the roof's
    /// edge (2) to its middle (5).
    fn cabin(&self, z: f32, k: f32) -> Vec3 {
        let roof = soft(ROOF, z);
        let foot = 0.5 * (curve(SHOULDER, z) + curve(MIDDLE, z)) - 0.03;
        let h = (roof - foot).max(0.0);
        let round = (h / 0.3).min(1.0);
        let low = soft(CABIN, z);
        let high = low - 0.19 * round;
        let points = [
            Vec2::new(low, foot),
            Vec2::new((low + high) / 2.0 + 0.022 * round, foot + 0.52 * h),
            Vec2::new(high + 0.012, roof - 0.062 * round),
            Vec2::new(high - 0.085, roof - 0.016 * round),
            Vec2::new(high * 0.5, roof - 0.003),
            Vec2::new(0.0, roof),
        ];
        let p = gently(&points, k);
        Vec3::new(p.x.max(0.0), p.y + self.road, z)
    }
}

/// The ends aren't flat: seen from above the nose and the tail are bowed,
/// and from the side the nose leans back and the tail hangs over.
fn bend(p: Vec3) -> Vec3 {
    let ease = |a: f32, b: f32| {
        let t = ((p.z - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let (nose, tail) = (ease(-1.70, -2.2), ease(1.80, 2.2));
    let out = p.x * p.x / 0.7;
    // Heights in the car's frame: the road is some 0.64 under its origin.
    p + Vec3::Z * (nose * (0.17 * out + 0.32 * (p.y + 0.26)) + tail * (-0.11 * out + 0.20 * (p.y - 0.10)))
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
/// the car: `zs` along by `ks` up; `uv`: where it is in the skin's picture.
fn panel(shape: &mut Shape, surface: Along, normal: Along, uv: &dyn Fn(f32, f32) -> Vec2, zs: &[f32], ks: &[f32]) {
    let points: Vec<(Vec3, Vec3, Vec2)> = zs.iter().flat_map(|&z| ks.iter().map(move |&k| (surface(z, k), normal(z, k), uv(z, k)))).collect();
    for side in [1.0f32, -1.0] {
        let flip = Vec3::new(side, 1.0, 1.0);
        let first = shape.positions.len() as u32;
        for &(p, n, uv) in &points {
            shape.vertex(p * flip, n * flip, Vec3::ONE, uv);
        }
        let w = ks.len() as u32;
        for i in 0..zs.len() as u32 - 1 {
            for j in 0..w - 1 {
                let a = first + i * w + j;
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

/// Adds a shape of its own, all in one patch of the picture.
fn attach(shape: &mut Shape, part: Shape, patch: Patch) {
    let first = shape.positions.len() as u32;
    let count = part.positions.len();
    shape.positions.extend(part.positions);
    shape.normals.extend(part.normals);
    shape.colors.extend(std::iter::repeat_n([1.0; 4], count));
    shape.uvs.extend(std::iter::repeat_n(patch.uv().to_array(), count));
    shape.indices.extend(part.indices.into_iter().map(|i| i + first));
}

/// `n` steps from `a` to `b`.
fn steps(a: f32, b: f32, n: usize) -> Vec<f32> {
    (0..=n).map(|i| a + (b - a) * i as f32 / n as f32).collect()
}

/// The body in two halves: only the rear one's lamps brighten.
fn body(car: &Car) -> (Shape, Shape) {
    let (mut front, mut rear) = (Shape::default(), Shape::default());
    let (nose, tail) = Car::ends();

    // Stations along the car, close together round the wheel arches and
    // where the ends turn.
    let mut zs = steps(-2.1, 2.1, 60);
    zs.extend(steps(nose, -2.1, 9));
    zs.extend(steps(2.1, tail, 10));
    for wheel in [car.front, car.rear] {
        zs.retain(|z| (z - wheel).abs() > ARCH + 0.03);
        for a in steps(0.0, PI, 26) {
            zs.push(wheel - ARCH * a.cos());
        }
        zs.extend([wheel - ARCH - 0.002, wheel + ARCH + 0.002]);
    }
    zs.push(0.0);
    zs.sort_by(f32::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let ks = steps(0.0, 7.0, 42);
    let middle = zs.iter().position(|z| z.abs() < 1e-3).unwrap_or(0);
    let on_body = |s: f32, k: f32| skin::on_body(s, car.above_arch(s, k));
    for (shape, zs) in [(&mut front, &zs[..=middle]), (&mut rear, &zs[middle..])] {
        panel(shape, &|s, k| car.body(s, k), &|s, k| car.body_normal(s, k), &on_body, zs, &ks);
    }

    // The faces that close the nose and the tail, bowed like all there.
    for (shape, s) in [(&mut front, nose), (&mut rear, tail)] {
        let facing = s.signum();
        let right: Vec<Vec3> = ks.iter().map(|&k| car.rounded(s, k)).collect();
        let ring: Vec<Vec3> = right.iter().copied().chain(right.iter().rev().map(|&p| p * Vec3::new(-1.0, 1.0, 1.0))).collect();
        let hub = Vec3::new(0.0, (right[0].y + right[right.len() - 1].y) / 2.0, right[0].z);
        const RINGS: usize = 7;
        let first = shape.positions.len() as u32;
        for r in 0..=RINGS {
            for &p in &ring {
                let p = hub.lerp(p, r as f32 / RINGS as f32);
                let across = |d: Vec3| bend(p + d) - bend(p - d);
                let normal = across(Vec3::X * 0.004).cross(across(Vec3::Y * 0.004)).normalize_or(Vec3::Z) * facing;
                let (x, y) = (p.x, p.y - car.road);
                shape.vertex(bend(p), normal, Vec3::ONE, if s < 0.0 { skin::on_nose(x, y) } else { skin::on_tail(x, y) });
            }
        }
        let n = ring.len() as u32;
        for r in 0..RINGS as u32 {
            for i in 0..n {
                let (a, b) = (first + r * n + i, first + r * n + (i + 1) % n);
                let (c, d) = (a + n, b + n);
                shape.indices.extend(if facing > 0.0 { [a, c, b, b, c, d] } else { [a, b, c, b, d, c] });
            }
        }
    }

    // The cabin.
    let cabin = |z: f32, k: f32| car.cabin(z, k);
    panel(&mut front, &cabin, &|z, k| slope(&cabin, z, k, 5.0), &skin::on_cabin, &steps(skin::CABIN_Z.0, skin::CABIN_Z.1, 56), &steps(0.0, 5.0, 30));

    // What stands out from it: the mirrors, pipes, fins, a lip in front.
    let (mut paint, mut matt, mut metal, mut mirror, mut pit) = (Shape::default(), Shape::default(), Shape::default(), Shape::default(), Shape::default());
    let mut fins = Shape::default();
    for side in [-1.0f32, 1.0] {
        let at = Vec3::new(side * 0.935, 0.962 + car.road, -0.43);
        let turn = Quat::from_rotation_y(side * 0.2);
        paint.egg(Transform::from_translation(at).with_rotation(turn), Vec3::new(0.112, 0.066, 0.085), Vec3::ONE);
        mirror.cuboid(Transform::from_translation(at + turn * Vec3::Z * 0.062).with_rotation(turn), Vec3::new(0.158, 0.084, 0.02), Vec3::ONE);
        matt.cuboid(Transform::from_xyz(side * 0.83, 0.912 + car.road, -0.43).with_rotation(Quat::from_rotation_z(side * 0.35)), Vec3::new(0.14, 0.032, 0.06), Vec3::ONE);
        for x in [0.545, 0.665] {
            let pipe = Transform::from_xyz(side * x, 0.415 + car.road, 2.04).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
            metal.round(pipe, 0.047, 0.050, 0.15, 20, Vec3::ONE);
            pit.round(pipe * Transform::from_xyz(0.0, 0.003, 0.0), 0.037, 0.040, 0.15, 20, Vec3::ONE);
        }
    }
    // Under the tail the floor rises, with fins along it.
    let floor = |x: f32, y: f32, z: f32| Vec3::new(x, y + car.road, z);
    fins.quad([floor(-0.49, 0.19, 1.70), floor(0.49, 0.19, 1.70), floor(0.49, 0.42, 2.12), floor(-0.49, 0.42, 2.12)], Vec3::ONE);
    let rise = Quat::from_rotation_x(-(0.23f32 / 0.42).atan());
    for x in [-0.48, -0.29, -0.10, 0.10, 0.29, 0.48] {
        fins.cuboid(Transform::from_translation(floor(x, 0.285, 1.93)).with_rotation(rise), Vec3::new(0.016, 0.075, 0.38), Vec3::ONE);
    }
    // The lip follows the nose round.
    let mut line: Vec<Vec3> = steps(-1.70, nose, 14).into_iter().map(|s| car.rounded(s, 0.0)).collect();
    let corner = line[line.len() - 1];
    line.extend(steps(corner.x, 0.0, 8).into_iter().skip(1).map(|x| Vec3::new(x, corner.y, corner.z)));
    let line: Vec<Vec3> = line.iter().copied().chain(line.iter().rev().skip(1).map(|&p| p * Vec3::new(-1.0, 1.0, 1.0))).collect();
    let n = line.len();
    let edge = |i: usize, out: f32, y: f32| {
        let along = line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)];
        let away = Vec3::new(-along.z, 0.0, along.x).normalize_or(Vec3::NEG_Z);
        let away = if away.dot(line[i].with_y(0.0)) < 0.0 { -away } else { away };
        (bend(line[i]) + away * out).with_y(y + car.road)
    };
    for i in 0..n - 1 {
        let quad = |a: (f32, f32), b: (f32, f32)| [edge(i, a.0, a.1), edge(i + 1, a.0, a.1), edge(i + 1, b.0, b.1), edge(i, b.0, b.1)];
        matt.quad(quad((-0.03, 0.245), (0.022, 0.182)), Vec3::ONE);
        matt.quad(quad((0.022, 0.182), (0.022, 0.160)), Vec3::ONE);
        matt.quad(quad((0.022, 0.160), (-0.20, 0.160)), Vec3::ONE);
    }

    // The floor, and the wheel wells' insides.
    pit.cuboid(Transform::from_xyz(0.0, 0.36 + car.road, -0.125), Vec3::new(1.22, 0.38, 3.65), Vec3::ONE);
    for wheel in [car.front, car.rear] {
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
                pit.quad(if side > 0.0 { [quad[3], quad[2], quad[1], quad[0]] } else { quad }, Vec3::ONE);
            }
            // And the wall behind it.
            let wall = |z: f32, y: f32| Vec3::new(side * 0.6, y + car.road, wheel + z);
            let quad = [wall(-ARCH, 0.17), wall(ARCH, 0.17), wall(ARCH, 0.74), wall(-ARCH, 0.74)];
            pit.quad(if side > 0.0 { [quad[1], quad[0], quad[3], quad[2]] } else { quad }, Vec3::ONE);
        }
    }
    for (part, patch) in [(paint, Patch::Paint), (matt, Patch::Matt), (mirror, Patch::Mirror), (pit, Patch::Pit)] {
        attach(&mut front, part, patch);
    }
    attach(&mut rear, metal, Patch::Metal);
    attach(&mut rear, fins, Patch::Matt);
    (front, rear)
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

/// The parts of a wheel, facing `out` (+1 right).
struct WheelParts {
    tyre: Shape,
    /// The rim's round part, the same however fast it turns.
    barrel: Shape,
    spokes: Shape,
    /// What the spokes are at speed: a haze, thinner further out.
    haze: Shape,
    /// The brake: steers with the wheel, doesn't turn with it.
    hub: Shape,
}

fn wheel(radius: f32, out: f32) -> WheelParts {
    let f = radius / 0.34;
    let scaled = |p: &[(f32, f32)]| p.iter().map(|&(r, x)| (r * f, x)).collect::<Vec<_>>();
    let (mut tyre, mut barrel, mut spokes, mut haze, mut hub) = (Shape::default(), Shape::default(), Shape::default(), Shape::default(), Shape::default());
    // Profiles run from the outside in, to be seen from around.
    let (rubber, groove) = (srgb(0.105, 0.105, 0.11), srgb(0.045, 0.045, 0.045));
    let flank = scaled(&[(0.222, 0.122), (0.232, 0.134), (0.243, 0.133), (0.250, 0.139), (0.275, 0.143), (0.300, 0.140), (0.306, 0.136), (0.325, 0.125), (0.336, 0.105), (0.34, 0.07)]);
    turned(&mut tyre, &flank, out, 48, rubber);
    let inside: Vec<_> = flank.iter().rev().map(|&(r, x)| (r, -x)).collect();
    turned(&mut tyre, &inside, out, 48, rubber);
    // The tread, grooves and all, as bands of one surface.
    for (k, pair) in [0.07, 0.054, 0.042, 0.007, -0.007, -0.042, -0.054, -0.07].windows(2).enumerate() {
        turned(&mut tyre, &scaled(&[(0.34, pair[0]), (0.34, pair[1])]), out, 48, if k % 2 == 1 { groove } else { rubber });
    }
    let metal = Vec3::ONE;
    let mut ring = scaled(&[(0.238, 0.129), (0.236, 0.135), (0.229, 0.136), (0.222, 0.130), (0.217, 0.116), (0.208, 0.09), (0.205, -0.11)]);
    turned(&mut barrel, &ring, out, 48, metal * 0.45);
    // Its inside, seen from outside the car.
    ring.reverse();
    turned(&mut barrel, &ring, out, 48, metal * 0.85);
    // Five pairs, broad at the hub, dished in, rounded over.
    const PAIRS: u32 = 5;
    for s in 0..PAIRS {
        for pair in [-1.0f32, 1.0] {
            let turn = Quat::from_rotation_x(TAU * s as f32 / PAIRS as f32 + pair * 0.17);
            let first = spokes.positions.len() as u32;
            const ALONG: u32 = 5;
            // Across: back, edge, crown, edge, back; which way each faces.
            const ACROSS: [(f32, f32, f32); 5] = [(1.5, -0.036, 1.0), (1.0, -0.006, 0.75), (0.0, 0.0, 0.0), (-1.0, -0.006, -0.75), (-1.5, -0.036, -1.0)];
            for i in 0..=ALONG {
                let t = i as f32 / ALONG as f32;
                let (r, w) = (0.030 + 0.190 * t, 0.022 - 0.008 * t + 0.010 * (t - 0.5).max(0.0).powi(2) * 4.0);
                let x = 0.070 + 0.046 * t * t;
                let slope = 0.46 * t;
                for (side, back, lean) in ACROSS {
                    let place = turn * Vec3::new(out * (x + back), r * f, side * w * f);
                    let normal = turn * Vec3::new(out * (1.0 - lean * lean).sqrt().max(0.12), -slope * (1.0 - lean.abs()), lean).normalize();
                    spokes.vertex(place, normal, metal * if lean.abs() == 1.0 { 0.55 } else { 1.0 }, Vec2::ZERO);
                }
            }
            for i in 0..ALONG {
                for j in 0..4 {
                    let a = first + i * 5 + j;
                    let b = a + 5;
                    spokes.indices.extend(if out > 0.0 { [a, b, a + 1, a + 1, b, b + 1] } else { [a, a + 1, b, a + 1, b + 1, b] });
                }
            }
        }
    }
    let axle = Quat::from_rotation_z(-out * FRAC_PI_2);
    barrel.round(Transform::from_xyz(out * 0.03, 0.0, 0.0).with_rotation(axle), 0.060 * f, 0.044 * f, 0.055, 24, metal * 0.9);
    let dish: Vec<(f32, f32)> = steps(0.225, 0.040, 8).into_iter().map(|r| (r * f, 0.068 + 0.046 * ((r - 0.030) / 0.190).powi(2))).collect();
    turned(&mut haze, &dish, out, 48, metal * 0.85);
    for (p, c) in haze.positions.iter().zip(&mut haze.colors) {
        let r = Vec2::new(p[1], p[2]).length();
        c[3] = (2.0 * PAIRS as f32 * 0.036 * f / (TAU * r)).min(0.9);
    }
    // Disc and caliper.
    hub.round(Transform::from_xyz(out * 0.005, 0.0, 0.0).with_rotation(axle), 0.172 * f, 0.172 * f, 0.022, 36, srgb(0.50, 0.50, 0.52));
    hub.round(Transform::from_xyz(out * 0.006, 0.0, 0.0).with_rotation(axle), 0.098 * f, 0.092 * f, 0.030, 24, srgb(0.13, 0.13, 0.14));
    let caliper = srgb(0.70, 0.05, 0.04);
    for k in -2..=2 {
        let a = -FRAC_PI_2 + 0.19 * k as f32;
        let at = Transform::from_rotation(Quat::from_rotation_x(a)) * Transform::from_xyz(out * 0.017, 0.150 * f, 0.0);
        hub.cuboid(at, Vec3::new(0.078, 0.058 * f, 0.034 * f), caliper);
    }
    WheelParts { tyre, barrel, spokes, haze, hub }
}

/// Spokes, seen while a wheel is slow; and their haze, once it is fast.
#[derive(Component)]
pub struct Spokes {
    car: Entity,
    index: usize,
    haze: bool,
}

/// From here the spokes would stand still or run backwards from frame to
/// frame, rad/s.
const HAZY: f32 = 24.0;

fn spokes_blur(cars: Query<&CarState>, mut spokes: Query<(&Spokes, &mut Visibility)>) {
    for (Spokes { car, index, haze }, mut visible) in &mut spokes {
        let Ok(state) = cars.get(*car) else { continue };
        let fast = state.wheels[*index].spin_rate.abs() > HAZY;
        visible.set_if_neq(if fast == *haze { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// What all cars of one build share.
struct Build {
    key: [u32; 4],
    front: (Arc<Shape>, Handle<Mesh>),
    rear: (Arc<Shape>, Handle<Mesh>),
    /// Left and right: tyre, barrel, spokes, haze, hub.
    wheels: [[Handle<Mesh>; 5]; 2],
    skin: Skin,
    surface: Handle<Image>,
    glow: Handle<Image>,
    /// The skin in the colours asked for so far.
    colors: HashMap<[u32; 7], Handle<Image>>,
}

/// And what cars of every build do.
struct Stuff {
    rubber: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    haze: Handle<StandardMaterial>,
    brake: Handle<StandardMaterial>,
    shade: Handle<Mesh>,
    shade_look: Handle<Image>,
}

#[derive(Default)]
pub struct Garage {
    build: Option<Build>,
    stuff: Option<Stuff>,
}

fn dress_cars(
    mut commands: Commands,
    cars: Query<(Entity, &CarSpec, Option<&Livery>, Has<Player>), Or<(Added<CarState>, Changed<Livery>)>>,
    mut garage: Local<Garage>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, spec, livery, player) in &cars {
        let livery = livery.copied().unwrap_or_default();
        // A new coat: start over.
        commands.entity(entity).despawn_related::<Children>();
        let Garage { build, stuff } = &mut *garage;
        let car = Car::new(spec);
        let key = [car.front, car.rear, car.radius, car.road].map(f32::to_bits);
        if build.as_ref().is_none_or(|b| b.key != key) {
            let clock = std::time::Instant::now();
            let wheels = Wheels { front: car.front, rear: car.rear, radius: car.radius, arch: ARCH };
            // Painted in place, before the ends are bent, by height above the road.
            let up = Vec3::Y * car.road;
            let (skin, surface, glow) = Skin::new(|s, k| car.rounded(s, k) - up, |z, k| car.cabin(z, k) - up, wheels);
            let (front, rear) = body(&car);
            *build = Some(Build {
                key,
                front: (Arc::new(front.clone()), meshes.add(front.mesh())),
                rear: (Arc::new(rear.clone()), meshes.add(rear.mesh())),
                wheels: [-1.0, 1.0].map(|out| {
                    let w = wheel(car.radius, out);
                    [w.tyre, w.barrel, w.spokes, w.haze, w.hub].map(|shape| meshes.add(shape.mesh()))
                }),
                skin,
                surface: images.add(surface),
                glow: images.add(glow),
                colors: HashMap::new(),
            });
            if std::env::var_os("RACING_FPS").is_some() {
                println!("a car's skin: {} ms", clock.elapsed().as_millis());
            }
        }
        let Some(build) = build else { continue };
        let stuff = stuff.get_or_insert_with(|| {
            let rim = StandardMaterial { base_color: Color::srgb(0.66, 0.67, 0.69), metallic: 0.9, perceptual_roughness: 0.30, ..default() };
            Stuff {
                rubber: materials.add(StandardMaterial { perceptual_roughness: 0.82, reflectance: 0.35, ..default() }),
                haze: materials.add(StandardMaterial { alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.45, ..rim.clone() }),
                metal: materials.add(rim),
                brake: materials.add(StandardMaterial { perceptual_roughness: 0.45, metallic: 0.4, ..default() }),
                shade: meshes.add(Plane3d::default().mesh().size(2.5, 5.1)),
                shade_look: images.add(shade_texture()),
            }
        });
        let linear = |c: Color| {
            let c = c.to_linear();
            Vec3::new(c.red, c.green, c.blue)
        };
        let [front, rear, rubber, metal, brake] = if livery.ghost {
            let air = materials.add(StandardMaterial {
                base_color: livery.paint.with_alpha(0.22),
                emissive: LinearRgba::rgb(0.02, 0.08, 0.12),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.5,
                ..default()
            });
            std::array::from_fn(|_| air.clone())
        } else {
            let (paint, stripes) = (linear(livery.paint), livery.stripes.map(linear));
            let s = stripes.unwrap_or(Vec3::NEG_ONE);
            let small = !player;
            let key = [paint.x.to_bits(), paint.y.to_bits(), paint.z.to_bits(), s.x.to_bits(), s.y.to_bits(), s.z.to_bits(), small as u32];
            if build.colors.len() > 12 {
                // Pictures still on a car stay, by its material.
                build.colors.clear();
            }
            let colors = build.colors.entry(key).or_insert_with(|| images.add(build.skin.colors(paint, stripes, small)));
            let lacquer = StandardMaterial {
                base_color_texture: Some(colors.clone()),
                metallic_roughness_texture: Some(build.surface.clone()),
                occlusion_texture: Some(build.surface.clone()),
                emissive_texture: Some(build.glow.clone()),
                emissive: HEADLIGHTS,
                perceptual_roughness: 1.0,
                metallic: 1.0,
                // Only where the skin says so, see `shaders`.
                clearcoat: 1.0,
                clearcoat_perceptual_roughness: 0.05,
                ..default()
            };
            let rear = StandardMaterial { emissive: tail_glow(false), ..lacquer.clone() };
            [materials.add(lacquer), materials.add(rear), stuff.rubber.clone(), stuff.metal.clone(), stuff.brake.clone()]
        };
        // Its own: it fades when the car leaves the ground.
        let shade = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            base_color_texture: Some(stuff.shade_look.clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 60.0,
            ..default()
        });
        commands.entity(entity).insert((Visibility::default(), Lamps(rear.clone()))).with_children(|car| {
            car.spawn((BodyLook, Transform::default(), Visibility::default())).with_children(|look| {
                for ((shape, mesh), material, rear) in [(&build.front, front, false), (&build.rear, rear, true)] {
                    look.spawn((Shell { car: entity, rear, shape: shape.clone(), mesh: mesh.clone(), shown: (0, 0, false) }, Mesh3d(mesh.clone()), MeshMaterial3d(material)));
                }
            });
            let road = spec.mount(0).y - spec.wheel_radius;
            if !livery.ghost {
                car.spawn((Underneath { down: 1.0 }, Mesh3d(stuff.shade.clone()), MeshMaterial3d(shade), NotShadowCaster, Transform::from_xyz(0.0, road + 0.03, 0.0)));
            }
            for index in 0..4 {
                let [tyre, barrel, spokes, haze, hub] = &build.wheels[index % 2];
                let at = Transform::from_translation(spec.mount(index));
                car.spawn((WheelLook { index, turns: true }, at, Visibility::default())).with_children(|look| {
                    look.spawn((Mesh3d(tyre.clone()), MeshMaterial3d(rubber.clone())));
                    look.spawn((Mesh3d(barrel.clone()), MeshMaterial3d(metal.clone())));
                    look.spawn((Spokes { car: entity, index, haze: false }, Mesh3d(spokes.clone()), MeshMaterial3d(metal.clone())));
                    if !livery.ghost {
                        look.spawn((Spokes { car: entity, index, haze: true }, Visibility::Hidden, Mesh3d(haze.clone()), MeshMaterial3d(stuff.haze.clone()), NotShadowCaster));
                    }
                });
                car.spawn((WheelLook { index, turns: false }, at, Visibility::default())).with_child((Mesh3d(hub.clone()), MeshMaterial3d(brake.clone())));
            }
        });
    }
}

const HEADLIGHTS: LinearRgba = LinearRgba::rgb(5.0, 5.3, 5.8);

fn tail_glow(braking: bool) -> LinearRgba {
    let glow = if braking { 16.0 } else { 3.2 };
    LinearRgba::rgb(glow, 0.045 * glow, 0.03 * glow)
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

/// The shade belongs to the road: it fades as the car leaves it. Two wheels
/// in the air over a kerb or a crest must not switch it off and on again.
fn underneath(
    time: Res<Time>,
    cars: Query<(&CarState, &Children)>,
    mut shades: Query<(&mut Underneath, &MeshMaterial3d<StandardMaterial>, &mut Visibility)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let k = 1.0 - (-12.0 * time.delta_secs()).exp();
    for (state, children) in &cars {
        let down = state.wheels.iter().filter(|w| w.grounded).count() as f32 / 4.0;
        for child in children.iter() {
            let Ok((mut shade, look, mut visible)) = shades.get_mut(child) else { continue };
            let level = |v: f32| (v * 16.0).round();
            let before = level(shade.down);
            shade.down += (down - shade.down) * k;
            let now = level(shade.down);
            if now != before && let Some(mut look) = materials.get_mut(&look.0) {
                look.base_color = Color::BLACK.with_alpha(now / 16.0);
                visible.set_if_neq(if now > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
}

/// Bends the body where it was hit, or puts the new one back on.
fn crumple(mut shells: Query<(&mut Shell, &mut Mesh3d, &MeshMaterial3d<StandardMaterial>)>, cars: Query<&Damage>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    for (mut shell, mut mesh, look) in &mut shells {
        let Ok(damage) = cars.get(shell.car) else { continue };
        let now = (damage.version, damage.dents.len(), damage.burnt);
        if shell.shown == now {
            continue;
        }
        shell.shown = now;
        mesh.0 = if damage.dents.is_empty() && !damage.burnt { shell.mesh.clone() } else { meshes.add(damage.bent(&shell.shape).mesh()) };
        if let Some(mut look) = materials.get_mut(&look.0).filter(|m| m.emissive_texture.is_some()) {
            if !shell.rear {
                let lamps = [-1.0, 1.0].iter().filter(|side| damage.lamp(FRONT_LAMP * Vec3::new(**side, 1.0, 1.0))).count();
                look.emissive = HEADLIGHTS * (lamps as f32 / 2.0);
            }
            // Soot does not shine.
            let shines = !damage.burnt as i32 as f32;
            (look.clearcoat, look.metallic, look.reflectance) = (shines, shines, 0.1 + 0.4 * shines);
        }
    }
}

fn brake_lamps(cars: Query<(&CarState, &Lamps, Option<&Damage>)>, mut materials: ResMut<Assets<StandardMaterial>>) {
    for (state, lamps, damage) in &cars {
        let whole = damage.map_or(2, |d| [-1.0, 1.0].iter().filter(|side| d.lamp(REAR_LAMP * Vec3::new(**side, 1.0, 1.0))).count());
        let glow = tail_glow(state.brake > 0.05 && state.power > 0.0) * (whole as f32 / 2.0);
        // (A ghost has no lamps.)
        let change = materials.get(&lamps.0).is_some_and(|m| m.emissive_texture.is_some() && m.emissive != glow);
        if change && let Some(mut material) = materials.get_mut(&lamps.0) {
            material.emissive = glow;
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
