//! The land around the driving: grass, hills beyond the flat, and trees.
//!
//! Everything is placed by hashes of its position, so it is the same every
//! run, and joined into chunks, so thousands of trees are a few dozen
//! draws. The hills can be driven on, and the trees stopped by.

use std::{collections::HashMap, f32::consts::TAU};

use avian3d::prelude::*;
use bevy::{math::Affine2, prelude::*};

use crate::{
    car::{Layer, Meadow},
    circuit::{Circuit, STEP, WIDTH},
    level::Build,
    shapes::{Shape, srgb},
    textures::{self, fbm, hash, noise},
    track::Piece,
    tracks::{Bed, TRACKS},
    trees::{self, Growth, tree},
};

/// Trees this close to the road are built, the others are pictures, m.
const NEAR: f32 = 42.0;

/// The land's mesh: a square this far out, in cells of this size, m.
const REACH: f32 = 3600.0;
const CELL: f32 = 25.0;
/// Paved: the proving ground, x and z from and to, on cell borders.
pub const APRON: (Vec2, Vec2) = (Vec2::new(-150.0, -1250.0), Vec2::new(175.0, 50.0));

/// How the land lies: level where something is built, hills beyond; or
/// rising and falling with a road.
#[derive(Resource)]
pub struct Flats {
    /// The parts that must stay flat: x and z from and to.
    flat: Vec<(Vec2, Vec2)>,
    /// Paved, on cell borders: the land leaves a hole for it.
    pub paved: Option<(Vec2, Vec2)>,
    /// What trees keep close round: x and z from and to.
    middle: (Vec2, Vec2),
    /// A road the land follows: a point of it every 8 m.
    road: Vec<Vec3>,
}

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
        let middle = (low - 40.0, high + 40.0);
        if circuit.track.bed == Bed::Land {
            let road = circuit.samples.iter().step_by((8.0 / STEP) as usize).map(|s| s.pos).collect();
            return Self { flat: Vec::new(), paved: None, middle, road };
        }
        let home = circuit.track.key == TRACKS[0].key;
        let flat = if home { vec![APRON, middle] } else { vec![middle] };
        Self { flat, paved: home.then_some(APRON), middle, road: Vec::new() }
    }

    /// Level and paved here, hills round it.
    pub fn pad(pad: (Vec2, Vec2)) -> Self {
        Self { flat: vec![pad], paved: Some(pad), middle: pad, road: Vec::new() }
    }

    /// How far a point is from the flat parts, m.
    fn out(&self, p: Vec2) -> f32 {
        if self.road.is_empty() {
            self.flat.iter().map(|r| beyond(r, p)).fold(f32::MAX, f32::min)
        } else {
            beyond(&self.middle, p)
        }
    }

    fn from_paved(&self, p: Vec2) -> f32 {
        self.paved.map_or(f32::MAX, |r| beyond(&r, p))
    }

    pub fn height(&self, p: Vec2) -> f32 {
        if !self.road.is_empty() {
            return self.beside_road(p);
        }
        let d = self.out(p);
        if d < 60.0 {
            return 0.0;
        }
        // Rolling at first, then ridges, higher the further out.
        let rolling = fbm(p.x / 260.0, p.y / 260.0, 0, 3, 41);
        let ridge = 1.0 - (2.0 * fbm(p.x / 1100.0 + 9.0, p.y / 1100.0, 0, 4, 77) - 1.0).abs();
        smoothstep(60.0, 420.0, d) * 34.0 * rolling + smoothstep(350.0, 2300.0, d) * 330.0 * ridge.powi(3)
    }

    /// Just under the road near it, and its height from further off mixed
    /// into the hills beyond.
    fn beside_road(&self, p: Vec2) -> f32 {
        // Every triangle the road lies over has its corners this near.
        const UNDER: f32 = 36.0;
        let (mut near, mut low) = (f32::MAX, f32::MAX);
        let (mut sum, mut all) = (0.0, 0.0);
        for q in &self.road {
            let d2 = q.xz().distance_squared(p);
            near = near.min(d2);
            if d2 < (UNDER + 8.0) * (UNDER + 8.0) {
                low = low.min(q.y);
            }
            let w = 1.0 / (d2 + 900.0).powi(2);
            sum += w * q.y;
            all += w;
        }
        let (d, around) = (near.sqrt(), sum / all);
        let low = if low < f32::MAX { low - 0.6 } else { around - 0.6 };
        let rolling = fbm(p.x / 210.0, p.y / 210.0, 0, 3, 41);
        let ridge = 1.0 - (2.0 * fbm(p.x / 1100.0 + 9.0, p.y / 1100.0, 0, 4, 77) - 1.0).abs();
        let wild = around + smoothstep(UNDER, 260.0, d) * 46.0 * (rolling - 0.35) + smoothstep(200.0, 1600.0, d) * 460.0 * ridge.powi(3);
        low.lerp(wild, smoothstep(UNDER, 150.0, d)).max(0.0)
    }
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Build, (land, woods).run_if(resource_exists::<Flats>));
    }
}

/// How lush the grass is, 0 dry to 1.
pub fn lush(p: Vec2) -> f32 {
    0.65 * noise(p.x / 90.0, p.y / 90.0, 0, 3) + 0.35 * noise(p.x / 31.0, p.y / 31.0, 0, 4)
}

/// Farmland: which field of a wobbly grid a place lies in. Two numbers of
/// that field, 0 to 1, and how far its edge is, in fields.
pub fn plot(p: Vec2) -> (f32, f32, f32) {
    const SIDE: f32 = 190.0;
    let q = Vec2::from_angle(0.35).rotate(p) / SIDE;
    let home = q.floor();
    let mut near = (f32::MAX, IVec2::ZERO);
    let mut next = f32::MAX;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cell = home + Vec2::new(dx as f32, dy as f32);
            let (x, y) = (cell.x as i32, cell.y as i32);
            let middle = cell + 0.5 + 0.55 * (Vec2::new(hash(x, y, 31), hash(x, y, 32)) - 0.5);
            // Fields are longer than wide, one way or the other.
            let d = (q - middle).abs();
            let far = if hash(x, y, 33) > 0.5 { d.x.max(d.y * 0.8) } else { d.y.max(d.x * 0.8) };
            if far < near.0 {
                next = near.0;
                near = (far, IVec2::new(x, y));
            } else {
                next = next.min(far);
            }
        }
    }
    (hash(near.1.x, near.1.y, 34), hash(near.1.x, near.1.y, 35), next - near.0)
}

/// Farmland away from the circuit: each field its own colour. How much of
/// that colour there is, too.
pub fn field(p: Vec2, from_flat: f32) -> (Vec3, f32) {
    let (r, s, _) = plot(p);
    let colors = [srgb(0.76, 0.66, 0.34), srgb(0.50, 0.40, 0.28), srgb(0.42, 0.52, 0.20), srgb(0.60, 0.58, 0.26), srgb(0.34, 0.44, 0.22)];
    let color = colors[(r * 4.99) as usize] * (0.9 + 0.2 * s);
    // Up on the hills it is meadow again.
    (color, 0.85 * smoothstep(40.0, 130.0, from_flat) * (1.0 - smoothstep(1000.0, 1900.0, from_flat)))
}

/// Where the woods are, 0 to 1.
pub fn wood(p: Vec2) -> f32 {
    fbm(p.x / 230.0 + 4.0, p.y / 230.0, 0, 3, 91)
}

fn land(
    mut commands: Commands,
    flats: Res<Flats>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    ground: Query<(Entity, &Piece)>,
) {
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
    let (dry, green, dark) = (srgb(0.56, 0.54, 0.34), srgb(0.38, 0.47, 0.23), srgb(0.23, 0.30, 0.16));
    let paved = |i: i32, j: i32| {
        let p = Vec2::new(at(i) + CELL / 2.0, at(j) + CELL / 2.0);
        flats.paved.is_some_and(|(low, high)| p.cmpgt(low).all() && p.cmplt(high).all())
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
                    let (crop, much) = field(p, flats.out(p));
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
    // Grass everywhere if nothing is paved.
    let paved = flats.paved.unwrap_or((Vec2::MAX, Vec2::MAX));
    commands.spawn((
        Name::new("Hills"),
        RigidBody::Static,
        Collider::trimesh(hill_corners, hills),
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        Meadow { paved },
        Transform::default(),
    ));
    for (entity, piece) in &ground {
        if matches!(piece, Piece::Ground { .. }) {
            commands.entity(entity).insert(Meadow { paved });
        }
    }
}

/// Seven metres of grass: blades over blades, clumps and dry patches, around
/// white, for the land's own colour to tint.
pub fn grass_texture() -> Image {
    const SIZE: usize = 1024;
    let mut field: Vec<[f32; 4]> = (0..SIZE * SIZE)
        .map(|i| {
            let light = 0.42 + 0.16 * hash((i % SIZE) as i32, (i / SIZE) as i32, 9);
            [light * 1.02, light * 0.98, light * 0.92, 1.0]
        })
        .collect();
    // The later ones on top, in more light.
    const BLADES: usize = 95_000;
    for k in 0..BLADES {
        let r = |n: i32| hash(k as i32, n, 18);
        let at = Vec2::new(r(0), r(1)) * SIZE as f32;
        let clump = fbm(at.x * 24.0 / SIZE as f32, at.y * 24.0 / SIZE as f32, 24, 3, 7);
        let long = 5.0 + 13.0 * r(2) * (0.4 + clump);
        let dir = Vec2::from_angle(r(3) * TAU);
        let bend = dir.perp() * (r(4) - 0.5) * 0.7;
        let light = (0.50 + 0.42 * k as f32 / BLADES as f32) * (0.72 + 0.40 * r(5)) + 0.34 * (clump - 0.5);
        let dry = smoothstep(0.80, 1.0, r(6) + 0.5 * (fbm(at.x * 12.0 / SIZE as f32, at.y * 12.0 / SIZE as f32, 12, 4, 17) - 0.5));
        let color = [light * (0.98 + 0.30 * dry), light * (1.0 + 0.04 * dry), light * (0.94 - 0.22 * dry), 1.0];
        for s in 0..long as usize {
            let t = s as f32 / long;
            let p = at + (dir + bend * t) * s as f32;
            let (x, y) = ((p.x as i32).rem_euclid(SIZE as i32) as usize, (p.y as i32).rem_euclid(SIZE as i32) as usize);
            field[y * SIZE + x] = color.map(|c| (c * (0.82 + 0.26 * t)).min(1.0));
        }
    }
    textures::tiling(SIZE, true, |x, y| field[y * SIZE + x])
}

/// The trees of one square of land.
#[derive(Default)]
struct Copse {
    grown: Growth,
    trunks: Vec<(Vec3, Quat, Collider)>,
}

fn woods(
    mut commands: Commands,
    circuit: Option<Res<Circuit>>,
    flats: Res<Flats>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // How far a point is from the road, coarsely: every 8 m of it.
    let samples = circuit.as_ref().map_or(&[][..], |c| &c.samples[..]);
    let road: Vec<Vec2> = samples.iter().step_by((8.0 / STEP) as usize).map(|s| s.pos.xz()).collect();
    let taken = circuit.as_ref().map_or(Vec::new(), |c| crate::roadside::kept_clear(c));
    let mut chunks: HashMap<(i32, i32), Copse> = HashMap::new();
    let mut plant = |p: Vec2, seed: u32, from_road: f32| {
        let r = |k: i32| hash(k, 2, seed);
        let at = Vec3::new(p.x, flats.height(p) - 0.1, p.y);
        let copse = chunks.entry(((p.x / 110.0).floor() as i32, (p.y / 110.0).floor() as i32)).or_default();
        let planes = if from_road < 260.0 { 3 } else { 2 };
        copse.trunks.push((at + Vec3::Y * 1.5, Quat::IDENTITY, Collider::cylinder(0.32, 4.0)));
        // Firs keep together, higher up more of them.
        if noise(p.x / 120.0, p.y / 120.0, 0, 55) + at.y / 160.0 > 0.58 + 0.2 * (r(3) - 0.5) {
            tree(&mut copse.grown, at, 9.0 + 9.0 * r(1), true, seed, from_road < NEAR, planes);
        } else {
            tree(&mut copse.grown, at, 8.0 + 6.5 * r(1), false, seed, from_road < NEAR, planes);
        }
    };
    // Two passes: near the circuit closely, the hills around more loosely.
    let (low, high) = flats.middle;
    let low_high = (low, high);
    let mut seed = 1000;
    for (spacing, low, high, inner) in [(11.0, low - 170.0, high + 170.0, None), (30.0, low - 1500.0, high + 900.0, Some((low - 170.0, high + 170.0)))] {
        let count = ((high - low) / spacing).as_ivec2();
        for j in 0..count.y {
            for i in 0..count.x {
                seed += 1;
                let r = |k: i32| hash(k, 1, seed);
                let p = low + (Vec2::new(i as f32, j as f32) + Vec2::new(r(0), r(1)) * 0.9) * spacing;
                if inner.is_some_and(|rect| beyond(&rect, p) == 0.0) || flats.from_paved(p) < 25.0 {
                    continue;
                }
                let density = wood(p);
                // Woods where the noise says so, elsewhere a tree here and there.
                let here = if density > 0.54 { r(2) < 0.80 } else { r(2) < 0.035 };
                if !here {
                    continue;
                }
                let from_road = if road.is_empty() { flats.out(p) } else { road.iter().map(|q| q.distance_squared(p)).fold(f32::MAX, f32::min).sqrt() };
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
        trees::bush(&mut copse.grown, Vec3::new(p.x, flats.height(p) + 0.55 * size, p.y), size, seed);
    };
    let n = samples.len();
    for i in (0..n).step_by(2) {
        for side in [-1.0f32, 1.0] {
            let seed = 90_000 + 2 * i as u32 + (side > 0.0) as u32;
            let s = &samples[i];
            // Clumps: where slow noise along the road says so.
            if noise(i as f32 * 0.045, side * 7.0, 0, 44) < 0.56 || hash(0, 13, seed) > 0.75 {
                continue;
            }
            let p = (s.pos + s.right * side * (WIDTH / 2.0 + 2.6 + 4.5 * hash(1, 13, seed))).xz();
            let clear = taken.iter().all(|(q, r)| q.distance(p) > *r) && road.iter().all(|q| q.distance(p) > WIDTH / 2.0 + 2.2);
            if clear {
                bush(chunks.entry(((p.x / 110.0).floor() as i32, (p.y / 110.0).floor() as i32)).or_default(), p, seed);
            }
        }
    }
    for k in 0..260 {
        let r = |n: i32| hash(n, 14, 70_000 + k);
        let p = low_high.0 - 420.0 + Vec2::new(r(0), r(1)) * (low_high.1 - low_high.0 + 840.0);
        let straw = srgb(0.80, 0.68, 0.36);
        // Only where the field is stubble, clear of road and paving.
        let (crop, much) = field(p, flats.out(p));
        let stubble = much > 0.3 && crop.x > 1.7 * crop.y - 0.05 && crop.x > 0.35;
        if stubble && road.iter().all(|q| q.distance(p) > 25.0) && flats.from_paved(p) > 20.0 && wood(p) < 0.5 {
            let at = Transform::from_xyz(p.x, flats.height(p) + 0.75, p.y).with_rotation(Quat::from_rotation_y(r(2) * TAU) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
            let copse = chunks.entry(((p.x / 110.0).floor() as i32, (p.y / 110.0).floor() as i32)).or_default();
            copse.grown.solid.round(at, 0.8, 0.8, 1.3, 14, straw * (0.8 + 0.3 * r(3)));
            copse.trunks.push((at.translation, at.rotation, Collider::cylinder(0.8, 1.3)));
        }
    }

    let material = materials.add(StandardMaterial { perceptual_roughness: 0.9, reflectance: 0.25, ..default() });
    let leaves = trees::foliage();
    let mut cut = |image: Image| {
        materials.add(StandardMaterial {
            base_color_texture: Some(images.add(image)),
            perceptual_roughness: 0.8,
            // No sheen: against the sun it glances off the wrong side of the
            // leaves and turns whole trees white.
            reflectance: 0.0,
            // Light from behind shines through the leaves.
            diffuse_transmission: 0.25,
            alpha_mode: AlphaMode::Mask(0.5),
            cull_mode: None,
            ..default()
        })
    };
    let (far, foliage) = (cut(trees::portraits(&leaves)), cut(leaves.image()));
    if std::env::var_os("RACING_FPS").is_some() {
        let count = |of: &dyn Fn(&Copse) -> usize| chunks.values().map(of).sum::<usize>();
        println!("trees: {} chunks, {} cards near, {} pictures", chunks.len(), count(&|c| c.grown.cards.indices.len() / 6), count(&|c| c.grown.far.indices.len() / 6));
    }
    for copse in chunks.into_values() {
        let trunks = if copse.trunks.is_empty() { vec![(Vec3::NEG_Y * 60.0, Quat::IDENTITY, Collider::sphere(0.1))] } else { copse.trunks };
        commands.spawn((
            Name::new("Trees"),
            RigidBody::Static,
            Collider::compound(trunks),
            CollisionLayers::new(Layer::Static, LayerMask::ALL),
        ));
        for (name, shape, material) in [("Wood", copse.grown.solid, &material), ("Leaves", copse.grown.cards, &foliage), ("Far trees", copse.grown.far, &far)] {
            if !shape.is_empty() {
                commands.spawn((Name::new(name), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone())));
            }
        }
    }
}
