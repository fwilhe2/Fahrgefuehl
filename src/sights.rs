//! What one remembers of the way: bridges over the great valleys, tunnels,
//! castles on their hills, towers, the harbour, the lake and the Alps.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;
use serde::Deserialize;

use crate::{
    landmarks,
    shapes::{Shape, srgb},
    textures::{fbm, hash},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
pub enum Kind {
    Windmill,
    TvTower,
    Cranes,
    Castle,
    Ruin,
    /// Kassel's Hercules, on his octagon and pyramid.
    Hercules,
    /// Cologne's cathedral, and Ulm's minster with its one spire.
    Dom,
    Muenster,
    /// Berlin's television tower.
    Alex,
    /// Frankfurt's towers.
    Skyline,
    /// Munich's stadium.
    Arena,
    /// The winding tower of a coal mine.
    Colliery,
    /// A power station's cooling towers.
    Cooling,
}

/// Something to be seen: where along the way (km), how far right of it (m),
/// and the hill it stands on: how high and how wide, m.
#[derive(Deserialize)]
pub struct Sight {
    pub kind: Kind,
    pub km: f64,
    pub aside: f32,
    pub hill: (f32, f32),
    /// Its place in the road's formula.
    #[serde(skip)]
    pub t: f64,
}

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
            Kind::Dom => dom(shape, at),
            Kind::Muenster => minster(shape, at),
            Kind::Alex => alex(shape, at),
            Kind::Skyline => skyline(shape, at),
            Kind::Arena => arena(shape, at),
            Kind::Colliery => colliery(shape, at),
            Kind::Cooling => cooling(shape, at),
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

/// A Gothic tower: storeys that step back, then a spire, `high` in all.
fn spire(shape: &mut Shape, at: Transform, wide: f32, high: f32, stone: Vec3) {
    for (from, to, w) in [(-0.05, 0.28, 1.0), (0.28, 0.48, 0.88), (0.48, 0.62, 0.72)] {
        shape.cuboid(at * Transform::from_xyz(0.0, high * (from + to) / 2.0, 0.0), Vec3::new(wide * w, high * (to - from), wide * w), stone);
        for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let corner = Vec3::new(x, 0.0, z) * wide * w * 0.5;
            shape.round(at * Transform::from_translation(corner + Vec3::Y * high * from), wide * 0.09, 0.05, high * (to - from) * 1.35, 6, stone * 0.85);
        }
        for turn in 0..4 {
            let face = at * Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2 * turn as f32));
            for x in [-0.2f32, 0.2] {
                shape.cuboid(face * Transform::from_xyz(x * wide * w, high * (from + 0.55 * (to - from)), wide * w * 0.5), Vec3::new(wide * 0.2, high * (to - from) * 0.6, 0.3), srgb(0.10, 0.11, 0.12));
            }
        }
    }
    shape.round(at * Transform::from_xyz(0.0, high * 0.62, 0.0), wide * 0.36, 0.1, high * 0.38, 8, stone * 0.92);
}

/// The nave behind the towers, its roof along z.
fn nave(shape: &mut Shape, at: Transform, long: f32, wide: f32, high: f32, stone: Vec3, roof: Vec3) {
    let turned = at * Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2));
    landmarks::house_of(shape, turned, Vec3::new(long, high, wide), stone, roof);
    landmarks::house_of(shape, turned, Vec3::new(long * 0.96, high * 0.5, wide * 1.8), stone * 0.95, roof);
    for k in 0..(long / 8.0) as i32 {
        for side in [-1.0f32, 1.0] {
            let z = (k as f32 + 0.5) * 8.0 - long / 2.0;
            shape.cuboid(at * Transform::from_xyz(side * wide * 0.92, high * 0.35, z), Vec3::new(1.4, high * 0.85, 1.2), stone * 0.85);
            shape.round(at * Transform::from_xyz(side * wide * 0.92, high * 0.77, z), 0.8, 0.05, high * 0.25, 6, stone * 0.8);
        }
    }
}

fn dom(shape: &mut Shape, at: Transform) {
    let stone = srgb(0.36, 0.34, 0.31);
    for side in [-1.0f32, 1.0] {
        spire(shape, at * Transform::from_xyz(side * 15.0, 0.0, 0.0), 21.0, 157.0, stone);
    }
    nave(shape, at * Transform::from_xyz(0.0, 0.0, 72.0), 126.0, 24.0, 45.0, stone, srgb(0.34, 0.42, 0.38));
    nave(shape, at * Transform::from_xyz(0.0, 0.0, 88.0) * Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2)), 82.0, 22.0, 45.0, stone, srgb(0.34, 0.42, 0.38));
    shape.round(at * Transform::from_xyz(0.0, 60.0, 88.0), 3.4, 0.1, 48.0, 8, srgb(0.30, 0.36, 0.33));
}

fn minster(shape: &mut Shape, at: Transform) {
    let stone = srgb(0.62, 0.57, 0.48);
    spire(shape, at, 24.0, 161.0, stone);
    nave(shape, at * Transform::from_xyz(0.0, 0.0, 66.0), 108.0, 20.0, 40.0, stone, srgb(0.42, 0.24, 0.18));
}

fn alex(shape: &mut Shape, at: Transform) {
    let (stone, steel) = (srgb(0.74, 0.73, 0.71), srgb(0.60, 0.63, 0.67));
    shape.round(at * Transform::from_xyz(0.0, -3.0, 0.0), 14.0, 6.0, 30.0, 20, stone);
    shape.round(at * Transform::from_xyz(0.0, 27.0, 0.0), 6.0, 3.2, 175.0, 16, stone);
    shape.egg(at * Transform::from_xyz(0.0, 214.0, 0.0), Vec3::splat(16.0), steel);
    shape.round(at * Transform::from_xyz(0.0, 210.0, 0.0), 16.2, 16.2, 3.0, 24, srgb(0.16, 0.19, 0.23));
    for (y, high, wide, red) in [(229.0, 30.0, 2.6, false), (259.0, 26.0, 1.9, true), (285.0, 24.0, 1.4, false), (309.0, 26.0, 0.9, true), (335.0, 30.0, 0.5, false)] {
        shape.round(at * Transform::from_xyz(0.0, y, 0.0), wide, wide * 0.85, high, 10, if red { srgb(0.80, 0.10, 0.07) } else { srgb(0.93, 0.93, 0.92) });
    }
}

/// A tower of offices: glass between ribs of stone.
fn office(shape: &mut Shape, at: Transform, size: Vec3, ribs: Vec3) {
    let glass = srgb(0.16, 0.24, 0.32);
    shape.cuboid(at * Transform::from_xyz(0.0, size.y / 2.0 - 2.0, 0.0), size + Vec3::Y * 4.0, glass);
    for k in 0..=6 {
        let f = k as f32 / 6.0 - 0.5;
        shape.cuboid(at * Transform::from_xyz(f * size.x, size.y / 2.0, 0.0), Vec3::new(1.0, size.y, size.z + 1.0), ribs);
        shape.cuboid(at * Transform::from_xyz(0.0, size.y / 2.0, f * size.z), Vec3::new(size.x + 1.0, size.y, 1.0), ribs);
    }
    for floor in 1..(size.y / 12.0) as i32 {
        shape.cuboid(at * Transform::from_xyz(0.0, 12.0 * floor as f32, 0.0), Vec3::new(size.x + 0.7, 1.4, size.z + 0.7), ribs);
    }
}

fn skyline(shape: &mut Shape, at: Transform) {
    let (pale, grey, red) = (srgb(0.82, 0.82, 0.80), srgb(0.55, 0.58, 0.60), srgb(0.52, 0.27, 0.22));
    // Across and back, how wide and how high: the Messeturm has a point, the
    // Commerzbank a mast.
    for (x, z, wide, high, color) in [(-240.0, 60.0, 40.0, 215.0, red), (-60.0, 0.0, 44.0, 235.0, pale), (10.0, 70.0, 38.0, 186.0, grey), (60.0, -30.0, 30.0, 155.0, grey), (92.0, -30.0, 30.0, 155.0, grey), (130.0, 60.0, 42.0, 200.0, pale), (-120.0, 80.0, 40.0, 168.0, grey), (180.0, 10.0, 36.0, 142.0, pale), (-170.0, -10.0, 34.0, 130.0, grey), (230.0, 80.0, 38.0, 176.0, grey), (300.0, 30.0, 40.0, 120.0, pale)] {
        office(shape, at * Transform::from_xyz(x, 0.0, z), Vec3::new(wide, high, wide), color);
    }
    shape.round(at * Transform::from_xyz(-240.0, 215.0, 60.0) * Transform::from_rotation(Quat::from_rotation_y(PI / 4.0)), 28.0, 0.2, 42.0, 4, red);
    shape.round(at * Transform::from_xyz(-60.0, 235.0, 0.0), 1.6, 0.6, 62.0, 8, pale);
}

fn arena(shape: &mut Shape, at: Transform) {
    // Cushions of white foil, row upon row, bulging in the middle.
    let rows = 7;
    for row in 0..rows {
        let bulge = |r: i32| (PI * (0.18 + 0.64 * r as f32 / rows as f32)).sin();
        let turned = at.with_scale(Vec3::new(1.22, 1.0, 1.0)) * Transform::from_xyz(0.0, 7.0 * row as f32, 0.0);
        shape.round(turned, 104.0 * bulge(row), 104.0 * bulge(row + 1), 6.6, 48, srgb(0.90, 0.91, 0.93) * (0.92 + 0.08 * (row % 2) as f32));
    }
    shape.round(at.with_scale(Vec3::new(1.22, 1.0, 1.0)) * Transform::from_xyz(0.0, 46.0, 0.0), 62.0, 56.0, 3.0, 48, srgb(0.40, 0.42, 0.45));
}

fn colliery(shape: &mut Shape, at: Transform) {
    let (steel, brick) = (srgb(0.42, 0.13, 0.10), srgb(0.46, 0.23, 0.17));
    // The two pairs of legs, and the wheels on top.
    for side in [-1.0f32, 1.0] {
        for (foot, top) in [(-16.0f32, -3.0f32), (24.0, 3.0)] {
            let (a, b) = (Vec3::new(side * 6.0, -2.0, foot), Vec3::new(side * 4.0, 52.0, top));
            shape.cuboid(at * Transform::from_translation((a + b) / 2.0).with_rotation(Quat::from_rotation_arc(Vec3::Y, (b - a).normalize())), Vec3::new(1.6, a.distance(b), 1.6), steel);
        }
        let wheel = at * Transform::from_xyz(side * 2.4, 54.0, 0.0) * Transform::from_rotation(Quat::from_rotation_z(-FRAC_PI_2));
        shape.round(wheel, 4.4, 4.4, 0.6, 20, steel * 0.7);
    }
    for y in [14.0, 28.0, 42.0, 52.0] {
        shape.cuboid(at * Transform::from_xyz(0.0, y, 3.0 * (1.0 - y / 52.0)), Vec3::new(12.0, 1.0, 34.0 * (1.0 - y / 60.0) + 4.0), steel);
    }
    for (x, z, size) in [(-34.0, 6.0, Vec3::new(30.0, 16.0, 40.0)), (34.0, 0.0, Vec3::new(34.0, 22.0, 26.0)), (0.0, 44.0, Vec3::new(60.0, 13.0, 18.0))] {
        shape.cuboid(at * Transform::from_xyz(x, size.y / 2.0 - 1.0, z), size, brick);
        shape.cuboid(at * Transform::from_xyz(x, size.y * 0.55, z), Vec3::new(size.x + 0.2, size.y * 0.4, size.z * 0.8), srgb(0.15, 0.18, 0.21));
    }
    shape.round(at * Transform::from_xyz(58.0, -2.0, 24.0), 3.4, 2.4, 64.0, 14, brick);
}

fn cooling(shape: &mut Shape, at: Transform) {
    let stone = srgb(0.66, 0.65, 0.62);
    // Waisted, as such towers are.
    let wide = |f: f32| 24.0 + 26.0 * (f - 0.74).powi(2) * 1.9;
    for (x, z) in [(-115.0, 0.0), (0.0, 30.0), (115.0, 0.0)] {
        for k in 0..9 {
            let (a, b) = (k as f32 / 9.0, (k + 1) as f32 / 9.0);
            shape.round(at * Transform::from_xyz(x, 128.0 * a - 1.0, z), wide(a), wide(b), 128.0 / 9.0, 28, stone * (0.92 + 0.08 * a));
        }
    }
    for x in [-60.0, 60.0] {
        shape.cuboid(at * Transform::from_xyz(x, 34.0, 95.0), Vec3::new(46.0, 74.0, 44.0), srgb(0.55, 0.58, 0.60));
        shape.round(at * Transform::from_xyz(x + 34.0, 0.0, 95.0), 6.0, 4.0, 165.0, 14, stone);
    }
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
