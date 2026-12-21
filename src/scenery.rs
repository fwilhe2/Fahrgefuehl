//! The land around the driving: grass, hills beyond the flat, and trees.
//!
//! Everything is placed by hashes of its position, so it is the same every
//! run, and joined into chunks, so thousands of trees are a few dozen
//! draws. The hills can be driven on; the trees have no colliders.

use std::{collections::HashMap, f32::consts::TAU};

use avian3d::prelude::*;
use bevy::{math::Affine2, prelude::*};

use crate::{
    car::Layer,
    circuit::{Circuit, STEP, WIDTH},
    shapes::{Shape, srgb},
    textures::{self, fbm, hash, noise},
};

/// The land's mesh: a square this far out, in cells of this size, m.
const REACH: f32 = 3600.0;
const CELL: f32 = 25.0;
/// Paved: the proving ground, x and z from and to, on cell borders.
pub const APRON: (Vec2, Vec2) = (Vec2::new(-150.0, -1250.0), Vec2::new(175.0, 50.0));

/// The parts that must stay flat: x and z from and to.
#[derive(Resource, Clone)]
struct Flats([(Vec2, Vec2); 2]);

fn beyond(rect: &(Vec2, Vec2), p: Vec2) -> f32 {
    (rect.0 - p).max(p - rect.1).max(Vec2::ZERO).length()
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Flats {
    fn new(circuit: &Circuit) -> Self {
        let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
        for s in &circuit.samples {
            low = low.min(s.pos.xz());
            high = high.max(s.pos.xz());
        }
        Self([APRON, (low - 40.0, high + 40.0)])
    }

    fn height(&self, p: Vec2) -> f32 {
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
        app.add_systems(Startup, (land, trees));
    }
}

/// How lush the grass is, 0 dry to 1.
fn lush(p: Vec2) -> f32 {
    0.65 * noise(p.x / 90.0, p.y / 90.0, 0, 3) + 0.35 * noise(p.x / 31.0, p.y / 31.0, 0, 4)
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
    let (dry, green, dark) = (srgb(0.56, 0.54, 0.30), srgb(0.37, 0.47, 0.17), srgb(0.20, 0.29, 0.13));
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
                    let color = dry.lerp(green, smoothstep(0.25, 0.65, lush(p))).lerp(dark, shade);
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
        Transform::default(),
    ));
    commands.insert_resource(flats);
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

/// A broad-leaved tree.
fn broadleaf(shape: &mut Shape, balls: &[(Vec<Vec3>, Vec<u32>); 2], at: Vec3, height: f32, seed: u32, fine: bool) {
    let r = |k: i32| hash(k, 5, seed);
    let trunk = height * 0.38;
    let bark = srgb(0.30, 0.24, 0.18);
    shape.round(Transform::from_translation(at - Vec3::Y * 0.4), height * 0.035, height * 0.022, trunk + 0.8, if fine { 6 } else { 4 }, bark);
    let color = srgb(0.36, 0.43, 0.15).lerp(srgb(0.24, 0.37, 0.14), r(0)).lerp(srgb(0.58, 0.50, 0.16), 0.55 * smoothstep(0.80, 1.0, r(1)));
    let heart = at + Vec3::Y * height * 0.58;
    let spread = height * 0.27;
    let ball = &balls[fine as usize];
    leaves(shape, ball, heart + Vec3::Y * height * 0.10, Vec3::new(spread, height * 0.27, spread), heart, color, seed);
    let lobes = if fine { 5 } else { 2 };
    for k in 0..lobes {
        let a = TAU * (k as f32 + 0.6 * r(10 + k)) / lobes as f32;
        let out = Vec3::new(a.cos(), 0.0, a.sin()) * spread * (0.62 + 0.3 * r(20 + k));
        let up = Vec3::Y * height * (0.16 * r(30 + k) - 0.07);
        let size = spread * (0.58 + 0.28 * r(40 + k));
        leaves(shape, ball, heart + out + up, Vec3::new(size, size * 0.85, size), heart, color * (0.88 + 0.22 * r(50 + k)), seed + 1 + k as u32);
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

fn trees(mut commands: Commands, circuit: Res<Circuit>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let flats = Flats::new(&circuit);
    let balls = [ball(0), ball(1)];
    // How far a point is from the road, coarsely: every 8 m of it.
    let road: Vec<Vec2> = circuit.samples.iter().step_by((8.0 / STEP) as usize).map(|s| s.pos.xz()).collect();
    let taken = crate::roadside::taken(&circuit);
    let mut chunks: HashMap<(i32, i32), Shape> = HashMap::new();
    let mut plant = |p: Vec2, seed: u32, from_road: f32| {
        let r = |k: i32| hash(k, 2, seed);
        let fine = from_road < 90.0;
        let at = Vec3::new(p.x, flats.height(p) - 0.1, p.y);
        let shape = chunks.entry(((p.x / 220.0).floor() as i32, (p.y / 220.0).floor() as i32)).or_default();
        // Firs keep together, higher up more of them.
        if noise(p.x / 120.0, p.y / 120.0, 0, 55) + at.y / 160.0 > 0.58 + 0.2 * (r(3) - 0.5) {
            fir(shape, at, 9.0 + 9.0 * r(1), seed, fine);
        } else {
            broadleaf(shape, &balls, at, 7.0 + 6.5 * r(1), seed, fine);
        }
    };
    // Two passes: near the circuit closely, the hills around more loosely.
    let [_, (low, high)] = flats.0;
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
    let material = materials.add(StandardMaterial { perceptual_roughness: 0.9, reflectance: 0.25, ..default() });
    for shape in chunks.into_values() {
        commands.spawn((Name::new("Trees"), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone())));
    }
}
