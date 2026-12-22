//! The land around the driving: grass, hills beyond the flat, and trees.
//!
//! Everything is placed by hashes of its position, so it is the same every
//! run, and joined into chunks, so thousands of trees are a few dozen
//! draws. The hills can be driven on; the trees have no colliders.

use std::{collections::HashMap, f32::consts::TAU};

use avian3d::prelude::*;
use bevy::{math::Affine2, prelude::*};

use crate::{
    car::{Layer, Meadow},
    circuit::{Circuit, STEP, WIDTH},
    shapes::{Shape, srgb},
    textures::{self, fbm, hash, noise},
    track::Piece,
};

/// The land's mesh: a square this far out, in cells of this size, m.
const REACH: f32 = 3600.0;
const CELL: f32 = 25.0;
/// Paved: the proving ground, x and z from and to, on cell borders.
pub const APRON: (Vec2, Vec2) = (Vec2::new(-150.0, -1250.0), Vec2::new(175.0, 50.0));

/// The parts that must stay flat: x and z from and to.
pub struct Flats([(Vec2, Vec2); 2]);

fn beyond(rect: &(Vec2, Vec2), p: Vec2) -> f32 {
    (rect.0 - p).max(p - rect.1).max(Vec2::ZERO).length()
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Flats {
    pub fn new(circuit: &Circuit) -> Self {
        let (low, high) = circuit.bounds();
        Self([APRON, (low - 40.0, high + 40.0)])
    }

    pub fn height(&self, p: Vec2) -> f32 {
        let d = beyond(&self.0[0], p).min(beyond(&self.0[1], p));
        if d < 60.0 {
            return 0.0;
        }
        // Rolling at first, then ridges, higher the further out.
        let rolling = fbm(p.x / 260.0, p.y / 260.0, 0, 3, 41);
        let ridge = 1.0 - (2.0 * fbm(p.x / 1100.0 + 9.0, p.y / 1100.0, 0, 4, 77) - 1.0).abs();
        smoothstep(60.0, 420.0, d) * 34.0 * rolling + smoothstep(350.0, 2300.0, d) * 330.0 * ridge.powi(3)
    }
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, land).add_systems(Startup, trees);
    }
}

/// How lush the grass is, 0 dry to 1.
fn lush(p: Vec2) -> f32 {
    0.65 * noise(p.x / 90.0, p.y / 90.0, 0, 3) + 0.35 * noise(p.x / 31.0, p.y / 31.0, 0, 4)
}

/// Farmland away from the circuit: each field its own colour, edges where
/// a wobbly grid's cells meet. How much of that colour there is, too.
fn field(p: Vec2, from_flat: f32) -> (Vec3, f32) {
    const SIDE: f32 = 190.0;
    let q = Vec2::from_angle(0.35).rotate(p) / SIDE;
    let home = q.floor();
    let mut near = (f32::MAX, IVec2::ZERO);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cell = home + Vec2::new(dx as f32, dy as f32);
            let (x, y) = (cell.x as i32, cell.y as i32);
            let middle = cell + 0.5 + 0.55 * (Vec2::new(hash(x, y, 31), hash(x, y, 32)) - 0.5);
            // Fields are longer than wide, one way or the other.
            let d = (q - middle).abs();
            let far = if hash(x, y, 33) > 0.5 { d.x.max(d.y * 0.8) } else { d.y.max(d.x * 0.8) };
            if far < near.0 {
                near = (far, IVec2::new(x, y));
            }
        }
    }
    let r = hash(near.1.x, near.1.y, 34);
    let colors = [srgb(0.76, 0.66, 0.34), srgb(0.50, 0.40, 0.28), srgb(0.42, 0.52, 0.20), srgb(0.60, 0.58, 0.26), srgb(0.34, 0.44, 0.22)];
    let color = colors[(r * 4.99) as usize] * (0.9 + 0.2 * hash(near.1.x, near.1.y, 35));
    // Up on the hills it is meadow again.
    (color, 0.85 * smoothstep(40.0, 130.0, from_flat) * (1.0 - smoothstep(1000.0, 1900.0, from_flat)))
}

/// Where the woods are, 0 to 1.
fn wood(p: Vec2) -> f32 {
    fbm(p.x / 230.0 + 4.0, p.y / 230.0, 0, 3, 91)
}

fn land(
    mut commands: Commands,
    circuit: Res<Circuit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    ground: Query<(Entity, &Piece)>,
) {
    let flats = Flats::new(&circuit);
    let grass = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(grass_texture())),
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        uv_transform: Affine2::from_scale(Vec2::splat(1.0 / 7.0)),
        ..default()
    });
    let cells = (2.0 * REACH / CELL) as i32;
    let at = |i: i32| i as f32 * CELL - REACH;
    let row = cells + 1;
    let heights: Vec<f32> = (0..row * row).map(|k| flats.height(Vec2::new(at(k % row), at(k / row)))).collect();
    let height = |i: i32, j: i32| heights[(j.clamp(0, cells) * row + i.clamp(0, cells)) as usize];
    let (dry, green, dark) = (srgb(0.55, 0.52, 0.33), srgb(0.38, 0.44, 0.22), srgb(0.21, 0.27, 0.15));
    let paved = |i: i32, j: i32| {
        let p = Vec2::new(at(i) + CELL / 2.0, at(j) + CELL / 2.0);
        p.cmpgt(APRON.0).all() && p.cmplt(APRON.1).all()
    };

    let mut hill_corners = Vec::new();
    let mut hills = Vec::new();
    const CHUNK: i32 = 36;
    for cj in (0..cells).step_by(CHUNK as usize) {
        for ci in (0..cells).step_by(CHUNK as usize) {
            let mut shape = Shape::default();
            let (w, h) = (CHUNK.min(cells - ci), CHUNK.min(cells - cj));
            for j in cj..=cj + h {
                for i in ci..=ci + w {
                    let p = Vec2::new(at(i), at(j));
                    let normal = Vec3::new(height(i - 1, j) - height(i + 1, j), 2.0 * CELL, height(i, j - 1) - height(i, j + 1)).normalize();
                    // Under the woods, and on the far slopes, darker.
                    let shade = smoothstep(0.5, 0.62, wood(p)) * 0.75;
                    let (crop, much) = field(p, beyond(&flats.0[0], p).min(beyond(&flats.0[1], p)));
                    let color = dry.lerp(green, smoothstep(0.25, 0.65, lush(p))).lerp(crop, much).lerp(dark, shade);
                    shape.vertex(Vec3::new(p.x, height(i, j), p.y), normal, color, p);
                }
            }
            for j in 0..h {
                for i in 0..w {
                    if paved(ci + i, cj + j) {
                        continue;
                    }
                    let k = (j * (w + 1) + i) as u32;
                    let below = k + w as u32 + 1;
                    shape.indices.extend([k, below, k + 1, k + 1, below, below + 1]);
                    let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| (ci + i + a, cj + j + b));
                    if corners.iter().any(|&(a, b)| height(a, b) > 0.02) {
                        let first = hill_corners.len() as u32;
                        hill_corners.extend(corners.map(|(a, b)| Vec3::new(at(a), height(a, b), at(b))));
                        hills.extend([[first, first + 2, first + 1], [first + 1, first + 2, first + 3]]);
                    }
                }
            }
            if !shape.is_empty() {
                commands.spawn((Name::new("Land"), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(grass.clone()), bevy::light::NotShadowCaster));
            }
        }
    }
    commands.spawn((
        Name::new("Hills"),
        RigidBody::Static,
        Collider::trimesh(hill_corners, hills),
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        Meadow { paved: APRON },
        Transform::default(),
    ));
    for (entity, piece) in &ground {
        if matches!(piece, Piece::Ground) {
            commands.entity(entity).insert(Meadow { paved: APRON });
        }
    }
}

/// Seven metres of grass: blades and clumps around white, for the land's
/// own colour to tint.
fn grass_texture() -> Image {
    const SIZE: usize = 512;
    textures::tiling(SIZE, true, |x, y| {
        let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
        let clump = fbm(u * 24.0, v * 24.0, 24, 3, 7);
        let blade = noise(u * 170.0, v * 60.0, 0, 8) * 0.5 + hash(x as i32, y as i32, 9) * 0.5;
        let fade = |t: f32| (t.min(1.0 - t) * 40.0).min(1.0);
        let edge = fade(u) * fade(v);
        let light = 0.70 + 0.26 * (clump - 0.5) + 0.34 * (blade - 0.5) * (0.3 + 0.7 * edge);
        let straw = smoothstep(0.60, 0.75, fbm(u * 12.0, v * 12.0, 12, 4, 17));
        [light * (1.0 + 0.10 * straw), light, light * (0.95 - 0.15 * straw), 1.0]
    })
}

/// A lump of leaves: a ball of faces pushed about by noise, lit softly as
/// if round.
fn leaves(shape: &mut Shape, ball: &(Vec<Vec3>, Vec<u32>), at: Vec3, size: Vec3, heart: Vec3, color: Vec3, seed: u32) {
    let first = shape.positions.len() as u32;
    for (k, v) in ball.0.iter().enumerate() {
        let bump = 0.80 + 0.42 * hash(k as i32, 0, seed);
        let p = at + *v * size * bump;
        let normal = (*v * 0.6 + (p - heart).normalize_or(Vec3::Y) * 0.6 + Vec3::Y * 0.15).normalize();
        // Darker inside and underneath.
        let light = 0.62 + 0.38 * (v.y * 0.5 + 0.5) + 0.22 * (hash(k as i32, 1, seed) - 0.5);
        shape.vertex(p, normal, color * light, Vec2::ZERO);
    }
    shape.indices.extend(ball.1.iter().map(|i| first + i));
}

fn ball(detail: u32) -> (Vec<Vec3>, Vec<u32>) {
    let mesh = Sphere::new(1.0).mesh().ico(detail).unwrap();
    // Weld the seams: the bumps must move shared corners together.
    let mut points: Vec<Vec3> = Vec::new();
    let map: Vec<u32> = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|a| a.as_float3())
        .unwrap()
        .iter()
        .map(|p| {
            let p = Vec3::from_array(*p);
            points.iter().position(|q| q.distance_squared(p) < 1e-6).unwrap_or_else(|| {
                points.push(p);
                points.len() - 1
            }) as u32
        })
        .collect();
    let indices = mesh.indices().unwrap().iter().map(|i| map[i]).collect();
    (points, indices)
}

/// Sprays of leaves standing out of a lump: cards with a texture, so its
/// edge is leaves, not a ball's.
fn sprays(cards: &mut Shape, at: Vec3, size: Vec3, heart: Vec3, color: Vec3, count: i32, seed: u32) {
    for k in 0..count {
        let r = |n: u32| hash(k, n as i32, seed + 77);
        // Spread evenly over the ball, but for its underside.
        let y = 1.0 - 1.55 * (k as f32 + 0.5) / count as f32;
        let a = k as f32 * 2.399_96 + r(0);
        let level = (1.0 - y * y).max(0.0).sqrt();
        let out = Vec3::new(level * a.cos(), y, level * a.sin());
        let p = at + out * size * (0.86 + 0.16 * r(1));
        let turn = Quat::from_rotation_arc(Vec3::Z, (out + Vec3::new(r(2) - 0.5, r(3) - 0.5, r(4) - 0.5) * 1.5).normalize()) * Quat::from_rotation_z(r(5) * TAU);
        let half = size.x * (0.44 + 0.22 * r(6));
        let (x, y2) = (turn * Vec3::X * half, turn * Vec3::Y * half);
        let normal = (out * 0.7 + (p - heart).normalize_or(Vec3::Y) * 0.5 + Vec3::Y * 0.25).normalize();
        let light = color * (0.72 + 0.34 * (y * 0.5 + 0.5) + 0.26 * (r(7) - 0.5));
        let first = cards.positions.len() as u32;
        for (c, uv) in [(-x - y2, (0.0, 1.0)), (x - y2, (1.0, 1.0)), (x + y2, (1.0, 0.0)), (y2 - x, (0.0, 0.0))] {
            cards.vertex(p + c, normal, light, Vec2::from(uv));
        }
        cards.indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

/// A spray of leaves on nothing.
fn spray_texture() -> Image {
    const SIZE: usize = 128;
    let leaves: Vec<(Vec2, f32, f32, f32)> = (0..46)
        .map(|k| {
            let r = |n: i32| hash(k, n, 401);
            let (a, d) = (r(0) * TAU, 0.80 * r(1).sqrt());
            (Vec2::from_angle(a) * d, a + (r(2) - 0.5) * 2.2, 0.17 + 0.09 * r(3), 0.74 + 0.36 * r(4))
        })
        .collect();
    textures::tiling(SIZE, true, |x, y| {
        let p = Vec2::new(x as f32, y as f32) / (SIZE as f32 / 2.0) - 1.0;
        let hit = leaves.iter().rev().find_map(|&(at, turn, size, light)| {
            let q = Vec2::from_angle(-turn).rotate(p - at) / size;
            // A leaf: pointed at both ends, a rib down the middle.
            let inside = q.x.abs() < 1.0 && q.y.abs() < 0.46 * (1.0 - q.x * q.x);
            inside.then(|| light * if q.y.abs() < 0.05 { 0.86 } else { 1.0 } * (0.92 + 0.10 * q.y.signum()))
        });
        match hit {
            Some(light) => [light, light, light * 0.92, 1.0],
            None => [0.8, 0.8, 0.75, 0.0],
        }
    })
}

/// A broad-leaved tree.
fn broadleaf(shape: &mut Shape, cards: &mut Shape, balls: &[(Vec<Vec3>, Vec<u32>); 2], at: Vec3, height: f32, seed: u32, fine: bool) {
    let r = |k: i32| hash(k, 5, seed);
    let trunk = height * 0.38;
    let bark = srgb(0.30, 0.24, 0.18);
    shape.round(Transform::from_translation(at - Vec3::Y * 0.4), height * 0.035, height * 0.022, trunk + 0.8, if fine { 6 } else { 4 }, bark);
    let color = srgb(0.36, 0.43, 0.15).lerp(srgb(0.24, 0.37, 0.14), r(0)).lerp(srgb(0.58, 0.50, 0.16), 0.55 * smoothstep(0.80, 1.0, r(1)));
    let heart = at + Vec3::Y * height * 0.58;
    let spread = height * 0.27;
    let ball = &balls[fine as usize];
    // Up close the lumps are the shade inside, the sprays the crown.
    let (inner, inside) = if fine { (color * 0.62, 0.90) } else { (color, 1.0) };
    let crown = Vec3::new(spread, height * 0.27, spread);
    leaves(shape, ball, heart + Vec3::Y * height * 0.10, crown * inside, heart, inner, seed);
    if fine {
        sprays(cards, heart + Vec3::Y * height * 0.10, crown, heart, color, 26, seed);
    }
    let lobes = if fine { 5 } else { 2 };
    for k in 0..lobes {
        let a = TAU * (k as f32 + 0.6 * r(10 + k)) / lobes as f32;
        let out = Vec3::new(a.cos(), 0.0, a.sin()) * spread * (0.62 + 0.3 * r(20 + k));
        let up = Vec3::Y * height * (0.16 * r(30 + k) - 0.07);
        let size = spread * (0.58 + 0.28 * r(40 + k));
        let (lobe, tint) = (Vec3::new(size, size * 0.85, size), 0.88 + 0.22 * r(50 + k));
        leaves(shape, ball, heart + out + up, lobe * inside, heart, inner * tint, seed + 1 + k as u32);
        if fine {
            sprays(cards, heart + out + up, lobe, heart, color * tint, 17, seed + 1 + k as u32);
        }
    }
}

/// A fir: skirts of branches, each a ragged cone.
fn fir(shape: &mut Shape, at: Vec3, height: f32, seed: u32, fine: bool) {
    let r = |k: i32| hash(k, 6, seed);
    shape.round(Transform::from_translation(at - Vec3::Y * 0.4), height * 0.022, height * 0.014, height * 0.25, 4, srgb(0.27, 0.20, 0.15));
    let color = srgb(0.17, 0.29, 0.17).lerp(srgb(0.25, 0.35, 0.16), r(0));
    let (tiers, sides) = if fine { (6, 9) } else { (3, 5) };
    for t in 0..tiers {
        let f = t as f32 / tiers as f32;
        let foot = height * (0.13 + 0.80 * f);
        let tip = (height * (0.13 + 0.80 * f + if fine { 0.30 } else { 0.46 })).min(height);
        let radius = height * 0.20 * (1.0 - f).powf(0.85) + height * 0.02;
        let top = at + Vec3::Y * tip;
        let turn = r(60 + t) * TAU;
        let first = shape.positions.len() as u32;
        shape.vertex(top, Vec3::Y, color * 1.15, Vec2::ZERO);
        for k in 0..sides {
            let a = turn + TAU * k as f32 / sides as f32;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let reach = radius * (0.78 + 0.44 * hash(k, t, seed));
            let droop = height * 0.035 * hash(k, t + 9, seed);
            shape.vertex(at + out * reach + Vec3::Y * (foot - droop), (out + Vec3::Y * 0.45).normalize(), color * (0.72 + 0.4 * hash(k, t + 20, seed)), Vec2::ZERO);
        }
        for k in 0..sides as u32 {
            shape.indices.extend([first, first + 1 + (k + 1) % sides as u32, first + 1 + k]);
        }
    }
}

/// The trees of one square of land.
#[derive(Default)]
struct Copse {
    solid: Shape,
    cards: Shape,
    trunks: Vec<(Vec3, Quat, Collider)>,
}

fn trees(
    mut commands: Commands,
    circuit: Res<Circuit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let flats = Flats::new(&circuit);
    let balls = [ball(0), ball(1)];
    // How far a point is from the road, coarsely: every 8 m of it.
    let road: Vec<Vec2> = circuit.samples.iter().step_by((8.0 / STEP) as usize).map(|s| s.pos.xz()).collect();
    let taken = crate::roadside::taken(&circuit);
    let mut chunks: HashMap<(i32, i32), Copse> = HashMap::new();
    let mut plant = |p: Vec2, seed: u32, from_road: f32| {
        let r = |k: i32| hash(k, 2, seed);
        let fine = from_road < 70.0;
        let at = Vec3::new(p.x, flats.height(p) - 0.1, p.y);
        let copse = chunks.entry(((p.x / 160.0).floor() as i32, (p.y / 160.0).floor() as i32)).or_default();
        copse.trunks.push((at + Vec3::Y * 1.5, Quat::IDENTITY, Collider::cylinder(0.32, 4.0)));
        // Firs keep together, higher up more of them.
        if noise(p.x / 120.0, p.y / 120.0, 0, 55) + at.y / 160.0 > 0.58 + 0.2 * (r(3) - 0.5) {
            fir(&mut copse.solid, at, 9.0 + 9.0 * r(1), seed, fine);
        } else {
            broadleaf(&mut copse.solid, &mut copse.cards, &balls, at, 7.0 + 6.5 * r(1), seed, fine);
        }
    };
    // Two passes: near the circuit closely, the hills around more loosely.
    let [_, (low, high)] = flats.0;
    let low_high = (low, high);
    let mut seed = 1000;
    for (spacing, low, high, inner) in [(11.0, low - 170.0, high + 170.0, None), (30.0, low - 1500.0, high + 900.0, Some((low - 170.0, high + 170.0)))] {
        let count = ((high - low) / spacing).as_ivec2();
        for j in 0..count.y {
            for i in 0..count.x {
                seed += 1;
                let r = |k: i32| hash(k, 1, seed);
                let p = low + (Vec2::new(i as f32, j as f32) + Vec2::new(r(0), r(1)) * 0.9) * spacing;
                if inner.is_some_and(|rect| beyond(&rect, p) == 0.0) || beyond(&APRON, p) < 25.0 {
                    continue;
                }
                let density = wood(p);
                // Woods where the noise says so, elsewhere a tree here and there.
                let here = if density > 0.54 { r(2) < 0.80 } else { r(2) < 0.035 };
                if !here {
                    continue;
                }
                let from_road = road.iter().map(|q| q.distance_squared(p)).fold(f32::MAX, f32::min).sqrt();
                if from_road > WIDTH / 2.0 + 11.0 && taken.iter().all(|(q, r)| q.distance(p) > *r) {
                    plant(p, seed, from_road);
                }
            }
        }
    }
    // Bushes in loose rows behind the walls, straw bales in the fields.
    let bush = |copse: &mut Copse, p: Vec2, seed: u32| {
        let r = |k: i32| hash(k, 12, seed);
        let size = 0.8 + 0.9 * r(0);
        let at = Vec3::new(p.x, flats.height(p) + 0.55 * size, p.y);
        let color = srgb(0.30, 0.40, 0.15).lerp(srgb(0.45, 0.47, 0.18), r(1));
        let half = Vec3::new(size * 1.1, size * 0.9, size * 1.1);
        leaves(&mut copse.solid, &balls[0], at, half * 0.85, at, color * 0.6, seed);
        sprays(&mut copse.cards, at, half, at, color, 12, seed);
    };
    let n = circuit.samples.len();
    for i in (0..n).step_by(2) {
        for side in [-1.0f32, 1.0] {
            let seed = 90_000 + 2 * i as u32 + (side > 0.0) as u32;
            let s = &circuit.samples[i];
            // Clumps: where slow noise along the road says so.
            if noise(i as f32 * 0.045, side * 7.0, 0, 44) < 0.56 || hash(0, 13, seed) > 0.75 {
                continue;
            }
            let p = (s.pos + s.right * side * (WIDTH / 2.0 + 2.6 + 4.5 * hash(1, 13, seed))).xz();
            let clear = taken.iter().all(|(q, r)| q.distance(p) > *r) && road.iter().all(|q| q.distance(p) > WIDTH / 2.0 + 2.2);
            if clear {
                bush(chunks.entry(((p.x / 160.0).floor() as i32, (p.y / 160.0).floor() as i32)).or_default(), p, seed);
            }
        }
    }
    for k in 0..260 {
        let r = |n: i32| hash(n, 14, 70_000 + k);
        let p = low_high.0 - 420.0 + Vec2::new(r(0), r(1)) * (low_high.1 - low_high.0 + 840.0);
        let straw = srgb(0.80, 0.68, 0.36);
        // Only where the field is stubble, clear of road and paving.
        let (crop, much) = field(p, beyond(&flats.0[0], p).min(beyond(&flats.0[1], p)));
        let stubble = much > 0.3 && crop.x > 1.7 * crop.y - 0.05 && crop.x > 0.35;
        if stubble && road.iter().all(|q| q.distance(p) > 25.0) && beyond(&APRON, p) > 20.0 && wood(p) < 0.5 {
            let at = Transform::from_xyz(p.x, flats.height(p) + 0.75, p.y).with_rotation(Quat::from_rotation_y(r(2) * TAU) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
            let copse = chunks.entry(((p.x / 160.0).floor() as i32, (p.y / 160.0).floor() as i32)).or_default();
            copse.solid.round(at, 0.8, 0.8, 1.3, 14, straw * (0.8 + 0.3 * r(3)));
            copse.trunks.push((at.translation, at.rotation, Collider::cylinder(0.8, 1.3)));
        }
    }

    let material = materials.add(StandardMaterial { perceptual_roughness: 0.9, reflectance: 0.25, ..default() });
    let foliage = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(spray_texture())),
        perceptual_roughness: 0.85,
        reflectance: 0.25,
        alpha_mode: AlphaMode::Mask(0.45),
        cull_mode: None,
        ..default()
    });
    for copse in chunks.into_values() {
        let trunks = if copse.trunks.is_empty() { vec![(Vec3::NEG_Y * 60.0, Quat::IDENTITY, Collider::sphere(0.1))] } else { copse.trunks };
        commands.spawn((
            Name::new("Trees"),
            Mesh3d(meshes.add(copse.solid.mesh())),
            MeshMaterial3d(material.clone()),
            RigidBody::Static,
            Collider::compound(trunks),
            CollisionLayers::new(Layer::Static, LayerMask::ALL),
        ));
        if !copse.cards.is_empty() {
            commands.spawn((Name::new("Leaves"), Mesh3d(meshes.add(copse.cards.mesh())), MeshMaterial3d(foliage.clone())));
        }
    }
}
