//! What one remembers of the way: bridges over the great valleys, tunnels,
//! castles on their hills, towers, the harbour, the lake and the Alps.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use crate::{
    landmarks,
    shapes::{Shape, srgb},
    textures::{fbm, hash},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Windmill,
    TvTower,
    Cranes,
    Castle,
    Ruin,
    /// Kassel's Hercules, on his octagon and pyramid.
    Hercules,
}

/// Something to be seen: where along the way (km), how far right of it (m),
/// and the hill it stands on: how high and how wide, m.
pub struct Sight {
    pub kind: Kind,
    pub km: f64,
    pub aside: f32,
    pub hill: (f32, f32),
}

const fn sight(kind: Kind, km: f64, aside: f32, high: f32, wide: f32) -> Sight {
    Sight { kind, km, aside, hill: (high, wide) }
}

pub const SIGHTS: [Sight; 17] = [
    sight(Kind::Windmill, 4.4, 95.0, 0.0, 1.0),
    sight(Kind::Windmill, 21.5, -105.0, 0.0, 1.0),
    sight(Kind::TvTower, 30.6, -470.0, 0.0, 1.0),
    sight(Kind::Cranes, 31.7, 210.0, 0.0, 1.0),
    sight(Kind::Cranes, 34.4, 180.0, 0.0, 1.0),
    sight(Kind::Cranes, 34.7, -230.0, 0.0, 1.0),
    sight(Kind::Windmill, 46.2, -100.0, 0.0, 1.0),
    sight(Kind::TvTower, 61.3, 430.0, 0.0, 1.0),
    sight(Kind::Castle, 75.5, 380.0, 95.0, 330.0),
    sight(Kind::Castle, 87.6, -400.0, 90.0, 320.0),
    sight(Kind::Hercules, 95.3, 560.0, 170.0, 620.0),
    sight(Kind::Castle, 134.4, -400.0, 85.0, 330.0),
    sight(Kind::Castle, 146.5, 370.0, 80.0, 300.0),
    sight(Kind::TvTower, 163.6, -500.0, 60.0, 500.0),
    sight(Kind::Castle, 173.0, 420.0, 130.0, 380.0),
    // The Hegau's old volcanoes; the ruin is the Hohentwiel's.
    sight(Kind::Ruin, 191.0, -430.0, 165.0, 330.0),
    sight(Kind::Ruin, 194.0, 520.0, 235.0, 400.0),
];

/// A hill of its own shape at `d` metres from its middle: steep, with a
/// little room on top.
pub fn hill((high, wide): (f32, f32), d: f32) -> f32 {
    let f = 1.0 - ((d - 28.0).max(0.0) / wide).min(1.0);
    high * f * f * (1.6 - 0.6 * f)
}

impl Sight {
    /// Puts it on `at`, which looks toward the road.
    pub fn build(&self, shape: &mut Shape, at: Transform, seed: u32) {
        match self.kind {
            Kind::Windmill => windmill(shape, at),
            Kind::TvTower => tv_tower(shape, at),
            Kind::Cranes => harbour(shape, at, seed),
            Kind::Castle => castle(shape, at),
            Kind::Ruin => ruin(shape, at),
            Kind::Hercules => hercules(shape, at),
        }
    }
}

fn windmill(shape: &mut Shape, at: Transform) {
    let (brick, thatch, white, wood) = (srgb(0.55, 0.28, 0.21), srgb(0.33, 0.27, 0.21), srgb(0.92, 0.92, 0.90), srgb(0.25, 0.20, 0.16));
    shape.round(at * Transform::from_xyz(0.0, -1.0, 0.0), 5.4, 4.8, 6.0, 8, brick);
    shape.round(at * Transform::from_xyz(0.0, 5.0, 0.0), 4.6, 2.9, 9.0, 8, thatch);
    shape.cuboid(at * Transform::from_xyz(0.0, 5.0, 0.0), Vec3::new(12.0, 0.25, 12.0), wood);
    shape.egg(at * Transform::from_xyz(0.0, 14.2, 0.0), Vec3::new(3.0, 2.2, 3.2), wood);
    for k in 0..4 {
        let arm = at * Transform::from_xyz(0.0, 14.5, -3.6) * Transform::from_rotation(Quat::from_rotation_z(0.5 + FRAC_PI_2 * k as f32));
        shape.cuboid(arm * Transform::from_xyz(0.0, 5.2, 0.0), Vec3::new(0.28, 10.4, 0.28), white);
        for bar in 0..9 {
            shape.cuboid(arm * Transform::from_xyz(0.85, 2.0 + bar as f32, 0.0), Vec3::new(1.7, 0.10, 0.10), white);
        }
        shape.cuboid(arm * Transform::from_xyz(1.7, 6.0, 0.0), Vec3::new(0.10, 8.2, 0.10), white);
    }
}

fn tv_tower(shape: &mut Shape, at: Transform) {
    let (stone, glass) = (srgb(0.72, 0.71, 0.68), srgb(0.20, 0.24, 0.29));
    shape.round(at * Transform::from_xyz(0.0, -3.0, 0.0), 6.0, 2.6, 133.0, 16, stone);
    for (y, foot, top, high, color) in [(118.0, 3.0, 11.0, 5.0, stone), (123.0, 11.4, 11.8, 3.2, glass), (126.2, 12.0, 12.0, 0.8, stone), (127.0, 9.6, 9.8, 3.0, glass), (130.0, 10.0, 3.0, 3.0, stone)] {
        shape.round(at * Transform::from_xyz(0.0, y, 0.0), foot, top, high, 20, color);
    }
    for (y, high, wide, red) in [(133.0, 18.0, 1.1, true), (151.0, 16.0, 0.8, false), (167.0, 14.0, 0.5, true)] {
        shape.round(at * Transform::from_xyz(0.0, y, 0.0), wide, wide * 0.8, high, 8, if red { srgb(0.80, 0.10, 0.07) } else { srgb(0.93, 0.93, 0.92) });
    }
}

/// Container cranes in a row, and what they unload.
fn harbour(shape: &mut Shape, at: Transform, seed: u32) {
    let colors = [srgb(0.10, 0.28, 0.55), srgb(0.72, 0.16, 0.10), srgb(0.16, 0.42, 0.28), srgb(0.80, 0.45, 0.10), srgb(0.78, 0.78, 0.75), srgb(0.28, 0.30, 0.33)];
    for n in 0..4 {
        let crane = at * Transform::from_xyz((n as f32 - 1.5) * 52.0, 0.0, 30.0);
        let color = if n % 2 == 0 { srgb(0.12, 0.34, 0.60) } else { srgb(0.75, 0.18, 0.12) };
        let mut put = |x: f32, y: f32, z: f32, size: Vec3| shape.cuboid(crane * Transform::from_xyz(x, y, z), size, color);
        for (x, z) in [(-9.0, -11.0), (9.0, -11.0), (-9.0, 11.0), (9.0, 11.0)] {
            put(x, 21.0, z, Vec3::new(1.5, 46.0, 1.5));
        }
        for z in [-11.0, 11.0] {
            put(0.0, 16.0, z, Vec3::new(18.0, 1.6, 1.4));
            put(0.0, 43.5, z, Vec3::new(18.0, 1.8, 1.6));
        }
        for x in [-3.0, 3.0] {
            // The boom; every other one is up.
            put(x, 43.0, 6.0, Vec3::new(1.3, 2.2, 52.0));
        }
        let up = n % 2 == 1;
        let boom = crane * Transform::from_xyz(0.0, 44.0, -20.0) * Transform::from_rotation(Quat::from_rotation_x(if up { 1.25 } else { 0.0 }));
        shape.cuboid(boom * Transform::from_xyz(0.0, 0.0, -21.0), Vec3::new(5.0, 1.8, 42.0), color);
        shape.cuboid(crane * Transform::from_xyz(0.0, 54.0, -11.0), Vec3::new(1.6, 20.0, 1.6), color);
        shape.cuboid(crane * Transform::from_xyz(0.0, 41.0, 4.0), Vec3::new(6.0, 4.0, 8.0), srgb(0.85, 0.85, 0.83));
    }
    for n in 0..110 {
        let r = |k: i32| hash(n, k, seed);
        let (x, z) = (((n % 22) as f32 - 10.5) * 9.0, -28.0 + 7.0 * (n / 22) as f32);
        for level in 0..(5.0 * r(0)) as i32 {
            shape.cuboid(at * Transform::from_xyz(x, 1.3 + 2.6 * level as f32, z), Vec3::new(8.4, 2.55, 2.5), colors[(hash(n, 9 + level, seed) * 5.99) as usize]);
        }
    }
}

fn tower(shape: &mut Shape, at: Transform, wide: f32, high: f32, stone: Vec3, roof: Option<Vec3>) {
    shape.round(at * Transform::from_xyz(0.0, -6.0, 0.0), wide * 1.06, wide, high + 6.0, 12, stone);
    match roof {
        Some(roof) => shape.round(at * Transform::from_xyz(0.0, high, 0.0), wide * 1.25, 0.05, wide * 2.6, 12, roof),
        None => {
            for k in 0..6 {
                let a = TAU * k as f32 / 6.0;
                shape.cuboid(at * Transform::from_xyz(a.cos() * wide * 0.85, high + 0.7, a.sin() * wide * 0.85), Vec3::splat(1.5), stone);
            }
        }
    }
}

fn castle(shape: &mut Shape, at: Transform) {
    let (stone, roof, slate) = (srgb(0.80, 0.75, 0.65), srgb(0.55, 0.24, 0.16), srgb(0.24, 0.26, 0.30));
    let ring = [(-24.0f32, -13.0f32), (24.0, -13.0), (24.0, 15.0), (-24.0, 15.0)];
    for (i, (x, z)) in ring.iter().enumerate() {
        let (to_x, to_z) = ring[(i + 1) % 4];
        let (a, b) = (Vec3::new(*x, 2.0, *z), Vec3::new(to_x, 2.0, to_z));
        shape.cuboid(at * Transform::from_translation((a + b) / 2.0).looking_to(b - a, Vec3::Y), Vec3::new(1.8, 18.0, a.distance(b)), stone);
        tower(shape, at * Transform::from_xyz(*x, 0.0, *z), 3.6, 15.0 + 2.0 * (i % 2) as f32, stone, Some(slate));
    }
    landmarks::house_of(shape, at * Transform::from_xyz(-4.0, 0.0, 8.0), Vec3::new(34.0, 16.0, 11.0), stone * 1.05, roof);
    landmarks::house_of(shape, at * Transform::from_xyz(16.0, 0.0, 0.0).with_rotation(Quat::from_rotation_y(FRAC_PI_2)), Vec3::new(20.0, 13.0, 9.0), stone, roof);
    tower(shape, at * Transform::from_xyz(-9.0, 0.0, -3.0), 4.6, 33.0, stone * 0.95, Some(slate));
}

fn ruin(shape: &mut Shape, at: Transform) {
    let stone = srgb(0.62, 0.58, 0.50);
    for k in 0..12 {
        let a = TAU * k as f32 / 12.0;
        let high = 3.0 + 11.0 * hash(k, 1, 611);
        let wall = at * Transform::from_xyz(a.cos() * 24.0, high / 2.0 - 3.0, a.sin() * 16.0).with_rotation(Quat::from_rotation_y(FRAC_PI_2 - a));
        shape.cuboid(wall, Vec3::new(11.5, high + 6.0, 1.6), stone * (0.85 + 0.25 * hash(k, 2, 611)));
    }
    tower(shape, at * Transform::from_xyz(8.0, 0.0, -2.0), 4.4, 21.0, stone, None);
    shape.cuboid(at * Transform::from_xyz(-9.0, 5.0, 3.0), Vec3::new(1.6, 22.0, 13.0), stone * 0.9);
    // The rock below it.
    for k in 0..14 {
        let a = TAU * k as f32 / 14.0;
        let size = 7.0 + 7.0 * hash(k, 3, 611);
        let place = at * Transform::from_xyz(a.cos() * 31.0, -9.0, a.sin() * 24.0).with_rotation(Quat::from_euler(EulerRot::XYZ, 0.3 * hash(k, 4, 611), a, 0.2));
        shape.cuboid(place, Vec3::new(size, 17.0, size), srgb(0.47, 0.45, 0.42));
    }
}

fn hercules(shape: &mut Shape, at: Transform) {
    let (stone, copper) = (srgb(0.58, 0.54, 0.47), srgb(0.33, 0.55, 0.46));
    let turned = Quat::from_rotation_y(PI / 8.0);
    shape.round(at * Transform::from_xyz(0.0, -6.0, 0.0).with_rotation(turned), 26.0, 25.0, 34.0, 8, stone);
    for k in 0..8 {
        let face = at * Transform::from_rotation(Quat::from_rotation_y(TAU * k as f32 / 8.0));
        for y in [6.0, 18.0] {
            shape.cuboid(face * Transform::from_xyz(0.0, y, -23.4), Vec3::new(8.0, 8.0, 1.2), srgb(0.12, 0.12, 0.13));
        }
    }
    let point = at * Transform::from_xyz(0.0, 28.0, 0.0);
    shape.round(point * Transform::from_rotation(Quat::from_rotation_y(PI / 4.0)), 9.0, 1.6, 27.0, 4, stone * 1.05);
    shape.cuboid(point * Transform::from_xyz(0.0, 28.0, 0.0), Vec3::new(3.4, 2.4, 3.4), stone);
    // The hero, leaning on his club.
    for (x, y, size) in [(-0.8, 30.8, Vec3::new(1.0, 4.0, 1.1)), (0.8, 30.8, Vec3::new(1.0, 4.0, 1.1)), (0.0, 34.4, Vec3::new(3.0, 3.8, 1.6)), (1.9, 32.4, Vec3::new(0.8, 5.5, 0.9))] {
        shape.cuboid(point * Transform::from_xyz(x, y, 0.0), size, copper);
    }
    shape.egg(point * Transform::from_xyz(0.0, 37.2, 0.0), Vec3::new(0.8, 1.1, 0.9), copper);
}

/// A sailing boat on the lake, its foot at the water.
pub fn boat(shape: &mut Shape, at: Transform, seed: u32) {
    let white = srgb(0.95, 0.95, 0.93);
    shape.egg(at * Transform::from_xyz(0.0, 0.15, 0.0), Vec3::new(1.1, 0.6, 3.6), if hash(1, 1, seed) > 0.4 { white } else { srgb(0.12, 0.20, 0.36) });
    shape.cuboid(at * Transform::from_xyz(0.0, 5.2, -0.4), Vec3::new(0.12, 10.0, 0.12), srgb(0.55, 0.55, 0.55));
    let p = |x: f32, y: f32, z: f32| at.transform_point(Vec3::new(x, y, z));
    for side in [0.03f32, -0.03] {
        let flip = |a: Vec3, b: Vec3, c: Vec3| if side > 0.0 { [a, b, c, c] } else { [a, c, b, b] };
        shape.quad(flip(p(side, 1.3, -0.3), p(0.5 + side, 1.3, 3.4), p(side, 9.8, -0.3)), white);
        shape.quad(flip(p(side, 1.2, -3.2), p(0.4 + side, 1.3, -0.6), p(side, 8.6, -0.5)), white * 0.95);
    }
}

/// The Alps from far away: a ring's southern part round the eye, `far` off.
/// They are painted with their own haze, whatever the air does.
pub fn alps(far: f32, haze: Vec3) -> Shape {
    let mut shape = Shape::default();
    const N: i32 = 420;
    let (rock, snow) = (srgb(0.27, 0.35, 0.50), srgb(0.95, 0.96, 0.99));
    // Two ranges, the nearer one lower and darker.
    for (range, high, back) in [(0u32, 1.0f32, 1.0f32), (1, 0.48, 0.93)] {
        let ridge = |a: f32| {
            let peaks = 1.0 - (2.0 * fbm(a * 13.0 + 40.0 * range as f32, 3.0, 0, 5, 71 + range) - 1.0).abs();
            let wide = 0.5 + 0.7 * fbm(a * 2.2, 9.0, 0, 2, 73);
            // Sinking toward east and west.
            far * high * 0.13 * (0.30 + 0.85 * peaks.powf(1.4)) * wide * (1.0 - (a / 1.25).powi(4)).max(0.0)
        };
        let rows = 7;
        for i in 0..=N {
            let a = (i as f32 / N as f32 - 0.5) * 2.5;
            let top = ridge(a);
            for row in 0..=rows {
                let f = row as f32 / rows as f32;
                let y = top * f;
                let share = y / (far * 0.075);
                // Snow above, broken up by the rock.
                let line = 0.50 + 0.6 * (fbm(a * 60.0, f * 3.0, 0, 3, 79) - 0.5);
                let white = if range == 0 { ((share - line) * 6.0).clamp(0.0, 1.0) } else { 0.0 };
                let light = 0.85 + 0.7 * (fbm(a * 95.0 + f * 5.0, f * 2.0, 0, 3, 83) - 0.5);
                let bare = if range == 0 { rock } else { rock * Vec3::new(0.75, 0.85, 0.9) };
                let color = (bare.lerp(snow, white) * light).lerp(haze, 0.22 + 0.6 * (1.0 - share * 2.2).clamp(0.0, 1.0));
                shape.vertex(Vec3::new(a.sin() * far * back, y - far * 0.004, -a.cos() * far * back), Vec3::Z, color, Vec2::ZERO);
            }
        }
        let first = range * (N as u32 + 1) * (rows as u32 + 1);
        for i in 0..N as u32 {
            for row in 0..rows as u32 {
                let p = first + i * (rows as u32 + 1) + row;
                let q = p + rows as u32 + 1;
                shape.indices.extend([p, q, p + 1, p + 1, q, q + 1]);
            }
        }
    }
    shape
}
