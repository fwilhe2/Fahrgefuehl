//! How the circuit looks: asphalt with the racing line's rubber on it,
//! paint, kerbs, walls, fences, and what stands beside the road.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    circuit::{Circuit, DECK, STEP, Sample, WALL_HEIGHT, WALL_THICK, WIDTH},
    landmarks::VILLAGE,
    level::Build,
    letters,
    night::Glows,
    race::{COUNTDOWN, Phase, Race},
    weather::Weather,
    shapes::{Shape, srgb},
    textures::{self, fbm, hash, noise},
    tracks::{Bed, TRACKS},
};

pub struct RoadsideVisuals;

impl Plugin for RoadsideVisuals {
    fn build(&self, app: &mut App) {
        app.add_systems(Build, (road, walls, beside, deck).run_if(resource_exists::<Circuit>)).add_systems(Update, (float, wet, start_lights));
    }
}

/// One of the five lamps under the gantry.
#[derive(Component)]
struct StartLamp(usize);

/// Red one after another on the grid, green at the start, then dark.
fn start_lights(race: Res<Race>, lamps: Query<(&StartLamp, &MeshMaterial3d<StandardMaterial>)>, mut materials: ResMut<Assets<StandardMaterial>>) {
    for (StartLamp(k), material) in &lamps {
        let glow = match race.phase {
            Phase::Countdown(left) if left < COUNTDOWN - 0.25 - 0.65 * *k as f32 => LinearRgba::rgb(16.0, 0.5, 0.2),
            Phase::Racing if race.clock < 2.5 => LinearRgba::rgb(0.6, 14.0, 2.5),
            _ => LinearRgba::BLACK,
        };
        if materials.get(&material.0).is_some_and(|m| m.emissive != glow)
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            m.emissive = glow;
        }
    }
}

/// A surface that shines when wet: how rough it is dry and wet, and its
/// colour dry.
#[derive(Component, Clone)]
pub struct Shines(pub f32, pub f32);

fn wet(weather: Res<Weather>, roads: Query<(&Shines, &MeshMaterial3d<StandardMaterial>)>, mut materials: ResMut<Assets<StandardMaterial>>, mut done: Local<(f32, Vec<AssetId<StandardMaterial>>)>) {
    // In steps too small to see; and what is new gets as wet as the rest.
    let wet = (weather.wet * 64.0).round() / 64.0;
    if done.0 != wet {
        *done = (wet, Vec::new());
    }
    for (Shines(dry, soaked), material) in &roads {
        if done.1.contains(&material.0.id()) {
            continue;
        }
        if let Some(mut m) = materials.get_mut(&material.0) {
            done.1.push(material.0.id());
            let part = |from: f32, to: f32| from + (to - from) * wet;
            m.perceptual_roughness = part(*dry, *soaked);
            m.base_color = Color::linear_rgb(part(1.0, 0.42), part(1.0, 0.43), part(1.0, 0.46));
            m.reflectance = part(0.35, 0.62);
        }
    }
}

/// Samples per mesh along the loop, so what's behind the camera is skipped.
const CHUNK: usize = 90;
/// The pit building's middle, on the left, and its length.
const PITS: (f32, f32) = (30.0, 110.0);
/// Where a point beside the road is: `metres` past the line, `u` right of
/// the middle, `y` up; x right, −z along the road.
pub fn beside_road(circuit: &Circuit, metres: f32, u: f32, y: f32) -> Transform {
    let pose = circuit.along(metres);
    let mut at = pose.translation + pose.rotation * Vec3::X * u;
    // As high as the road where it climbs.
    at.y = y + base(circuit, metres);
    Transform::from_translation(at).with_rotation(pose.rotation)
}

/// Where the lamps are of the `k`-th mast beside the start straight, which
/// stand there day and night.
pub fn mast_head(circuit: &Circuit, k: usize) -> Vec3 {
    let mut at = beside_road(circuit, -40.0 + 45.0 * k as f32, -(WIDTH / 2.0 + if k < 4 { 24.0 } else { 6.0 }), 0.0);
    at.rotation *= Quat::from_rotation_y(PI);
    at.transform_point(Vec3::new(-0.6, 17.0, 0.0))
}

/// How high things beside the road stand: on level ground, or with a road
/// that climbs.
fn base(circuit: &Circuit, metres: f32) -> f32 {
    let sample = circuit.at_line(metres);
    // The low edge of a banked road.
    let low = sample.pos.y - 0.5 * WIDTH * sample.lean.tan().abs() - 0.05;
    if circuit.track.bed == Bed::Flat || low < 0.3 { 0.0 } else { low }
}

/// Circles something stands in: middle and radius.
pub fn taken(circuit: &Circuit) -> Vec<(Vec2, f32)> {
    let track = circuit.track;
    let mut circles = Vec::new();
    let mut row = |middle: f32, u: f32, length: f32, radius: f32| {
        let n = (length / 12.0).ceil() as i32;
        for k in 0..=n {
            let at = beside_road(circuit, middle + (k as f32 / n as f32 - 0.5) * length, u, 0.0);
            circles.push((at.translation.xz(), radius));
        }
    };
    for &(at, side, length) in track.stands {
        row(at, side * 17.0, length + 10.0, 15.0);
    }
    row(PITS.0, -24.0, PITS.1 + 20.0, 20.0);
    for &(at, side, _) in track.boards {
        row(at - 12.0, side * 12.0, 30.0, 9.0);
    }
    for &(at, _) in track.bridges {
        row(at, -16.0, 1.0, 11.0);
        row(at, 16.0, 1.0, 11.0);
    }
    if track.key == TRACKS[0].key {
        circles.push(VILLAGE);
    }
    circles
}

/// And those nothing should grow in, either: a view of the village from the
/// end of the start straight.
pub fn kept_clear(circuit: &Circuit) -> Vec<(Vec2, f32)> {
    let mut circles = taken(circuit);
    if circuit.track.key != TRACKS[0].key {
        return circles;
    }
    for k in 0..8 {
        let t = k as f32 / 8.0;
        circles.push((Vec2::new(425.0, -560.0).lerp(VILLAGE.0, t), 34.0 + 60.0 * t));
    }
    circles
}

impl Shape {
    /// A ribbon: rows of points, each row across, the rows following each
    /// other along; seen from above when the rows run left to right.
    /// Shaded smooth along and across.
    pub fn ribbon(&mut self, rows: &[Vec<(Vec3, Vec3, Vec2)>], tangents: bool) {
        let first = self.positions.len() as u32;
        let (n, w) = (rows.len(), rows[0].len());
        for (r, row) in rows.iter().enumerate() {
            for (c, &(p, color, uv)) in row.iter().enumerate() {
                let across = row[(c + 1).min(w - 1)].0 - row[c.saturating_sub(1)].0;
                let along = rows[(r + 1).min(n - 1)][c].0 - rows[r.saturating_sub(1)][c].0;
                self.vertex(p, across.cross(along).normalize_or(Vec3::Y), color, uv);
                if tangents {
                    self.tangents.push(across.normalize_or(Vec3::X).extend(1.0).to_array());
                }
            }
        }
        for r in 0..n as u32 - 1 {
            for c in 0..w as u32 - 1 {
                let i = first + r * w as u32 + c;
                let j = i + w as u32;
                self.indices.extend([i, i + 1, j, i + 1, j + 1, j]);
            }
        }
    }
}

fn road(
    mut commands: Commands,
    circuit: Res<Circuit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let samples = &circuit.samples;
    let n = samples.len();
    let asphalt = images.add(asphalt_texture());
    let surface = materials.add(StandardMaterial {
        base_color_texture: Some(asphalt.clone()),
        normal_map_texture: Some(images.add(textures::normals(1024, 0.55, |x, y| grain(x, y, 1024)))),
        perceptual_roughness: 0.78,
        reflectance: 0.35,
        ..default()
    });
    // A whole number of tiles round the loop.
    let tile = circuit.length / (circuit.length / 4.0).round();
    const COLUMNS: usize = 26;
    for from in (0..n).step_by(CHUNK) {
        let rows: Vec<_> = (from..=(from + CHUNK).min(n))
            .map(|k| {
                let i = k % n;
                let s = &samples[i];
                // More rubber where the tyres work: corners and braking.
                let ahead = circuit.plan[(i + 12) % n];
                let work = (s.curvature.abs() * 60.0 + ((circuit.plan[i] - ahead) / 6.0).max(0.0)).min(1.0);
                (0..=COLUMNS)
                    .map(|c| {
                        let u = (c as f32 / COLUMNS as f32 - 0.5) * WIDTH;
                        let along = k as f32 * STEP;
                        let mut shade = 0.86 + 0.34 * (fbm(u * 0.22, along * 0.035, 0, 3, 61) - 0.5);
                        let off = u - circuit.ideal[i];
                        let track = (-((off.abs() - 0.72) / 0.55).powi(2)).exp();
                        let wide = (-(off / 2.6).powi(2)).exp();
                        shade *= 1.0 - (0.16 + 0.36 * work) * track - 0.14 * wide;
                        // Dust gathers off line, by the walls.
                        let dust = ((u.abs() - WIDTH / 2.0 + 1.3) / 1.3).clamp(0.0, 1.0);
                        let color = Vec3::splat(shade).lerp(Vec3::new(1.35, 1.20, 0.95), 0.45 * dust * (0.4 + noise(u, along * 0.2, 0, 62)));
                        (s.across(u, 0.0), color, Vec2::new(u / 4.0, along / tile))
                    })
                    .collect()
            })
            .collect();
        let mut shape = Shape::default();
        shape.ribbon(&rows, true);
        commands.spawn((Name::new("Asphalt"), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(surface.clone()), Shines(0.78, 0.16), NotShadowCaster));
    }

    // Paint, a little worn: the asphalt's grain shows through.
    let paint = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(paint_texture())),
        perceptual_roughness: 0.55,
        depth_bias: 20.0,
        ..default()
    });
    let white = srgb(0.93, 0.93, 0.90);
    let (red, yellow, black) = (srgb(0.78, 0.10, 0.07), srgb(0.95, 0.72, 0.08), srgb(0.04, 0.04, 0.045));
    let line = circuit.lines[0];
    let point = |s: &Sample, u: f32, lift: f32| s.across(u, lift);
    for from in (0..n).step_by(CHUNK) {
        let mut shape = Shape::default();
        let end = (from + CHUNK).min(n);
        for side in [-1.0f32, 1.0] {
            let u = side * (WIDTH / 2.0 - 0.55);
            let rows: Vec<_> = (from..=end)
                .map(|k| {
                    let s = &samples[k % n];
                    let v = k as f32 * STEP / 2.0;
                    vec![(point(s, u - 0.09, 0.012), white, Vec2::new(0.0, v)), (point(s, u + 0.09, 0.012), white, Vec2::new(0.09, v))]
                })
                .collect();
            shape.ribbon(&rows, false);
        }
        // Kerbs: inside a corner, and outside where the line runs out of it.
        for k in from..end {
            let s = &samples[k];
            let bend = s.curvature;
            let behind = samples[(k + n - 14) % n].curvature;
            let mut sides = Vec::new();
            if bend.abs() > 1.0 / 100.0 {
                sides.push(-bend.signum());
            }
            if behind.abs() > 1.0 / 100.0 && bend.abs() <= behind.abs() && bend * behind >= 0.0 && samples[(k + 14) % n].curvature != bend || (bend == 0.0 && behind.abs() > 1.0 / 100.0) {
                sides.push(behind.signum());
            }
            for side in sides {
                let next = &samples[(k + 1) % n];
                for half in 0..2 {
                    let t = |p: Vec3, q: Vec3, t: f32| p.lerp(q, t);
                    let (t0, t1) = (half as f32 / 2.0, (half + 1) as f32 / 2.0);
                    let color = if (k + half) % 2 == 0 { red } else { white };
                    // Rising from the road to a rounded back.
                    let profile = [(WIDTH / 2.0 - 1.25, 0.014), (WIDTH / 2.0 - 0.75, 0.045), (WIDTH / 2.0 - 0.1, 0.06)];
                    let row = |f: f32| -> Vec<(Vec3, Vec3, Vec2)> {
                        let mut row: Vec<_> = profile
                            .iter()
                            .map(|&(u, lift)| (t(point(s, side * u, lift), point(next, side * u, lift), f), color, Vec2::new(u, (k as f32 + f) * STEP / 2.0)))
                            .collect();
                        if side < 0.0 {
                            row.reverse();
                        }
                        row
                    };
                    shape.ribbon(&[row(t0), row(t1)], false);
                }
            }
        }
        commands.spawn((Name::new("Paint"), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(paint.clone()), Shines(0.55, 0.2), NotShadowCaster));
    }

    // The start: chequers, the grid's boxes, the name; and sector lines.
    let mut shape = Shape::default();
    let flat = |metres: f32, u: f32| {
        let mut at = beside_road(&circuit, metres, u, samples[line].pos.y + 0.014 - base(&circuit, metres));
        // Lying on the road, read by someone driving over it.
        at.rotation *= Quat::from_rotation_x(-FRAC_PI_2);
        at
    };
    let patch = |shape: &mut Shape, metres: f32, u: f32, size: Vec2, color: Vec3| {
        let at = flat(metres, u);
        let p = |x: f32, y: f32| at.transform_point(Vec3::new(x * size.x / 2.0, y * size.y / 2.0, 0.0));
        shape.quad([p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)], color);
    };
    const SQUARE: f32 = 0.65;
    for row in 0..4 {
        for col in 0..20 {
            let u = (col as f32 - 9.5) * SQUARE;
            let at = flat(0.0, u).transform_point(Vec3::new(0.0, (row as f32 - 1.5) * SQUARE, 0.0));
            let r = flat(0.0, u).rotation;
            let h = SQUARE / 2.0;
            let p = |x: f32, y: f32| at + r * Vec3::new(x * h, y * h, 0.0);
            shape.quad([p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)], if (row + col) % 2 == 0 { white } else { black });
        }
    }
    for slot in 0..8 {
        let metres = -10.0 - 8.0 * slot as f32;
        let u = if slot % 2 == 0 { -3.0 } else { 3.0 };
        patch(&mut shape, metres, u, Vec2::new(2.5, 0.15), white);
        for side in [-1.0, 1.0] {
            patch(&mut shape, metres - 2.0, u + side * 1.2, Vec2::new(0.12, 2.2), white);
        }
    }
    let mut name = flat(30.0, 0.0);
    // Stretched along the road, as road writing is.
    name.scale = Vec3::new(1.0, 5.0, 1.0);
    shape.text(name, "FAHRGEFÜHL", 1.25, white * 0.9);
    for &i in &circuit.lines[1..] {
        let (a, b) = (&samples[i], &samples[(i + 1) % n]);
        let (u, half) = (WIDTH / 2.0, 0.2);
        let to = |u: f32, f: f32| point(a, u, 0.014).lerp(point(b, u, 0.014), f);
        shape.quad([to(-u, 0.0), to(u, 0.0), to(u, half), to(-u, half)], yellow);
    }
    commands.spawn((Name::new("Start"), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(paint), NotShadowCaster));
}

/// A stone of the asphalt every few pixels, jumbled: which one lies here,
/// and how far from its middle, 0 to 1.
fn stone(x: usize, y: usize, size: usize, across: f32) -> (f32, f32) {
    let cells = (size as f32 / across).round() as i32;
    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * cells as f32 / size as f32;
    let home = p.floor();
    let mut near = (f32::MAX, 0.0);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cell = home + Vec2::new(dx as f32, dy as f32);
            let (i, j) = ((cell.x as i32).rem_euclid(cells), (cell.y as i32).rem_euclid(cells));
            let d = (cell + 0.5 + 0.7 * (Vec2::new(hash(i, j, 38), hash(i, j, 39)) - 0.5) - p).length();
            if d < near.0 {
                near = (d, hash(i, j, 40));
            }
        }
    }
    (near.1, (near.0 / 0.75).min(1.0))
}

/// The asphalt's stones, as height 0 to 1.
fn grain(x: usize, y: usize, size: usize) -> f32 {
    let (which, off) = stone(x, y, size, 2.6);
    0.5 * which + 0.5 * (1.0 - off * off)
}

/// Four metres of asphalt: stones about a centimetre across, grey, a few of
/// them pale, in black binder.
pub fn asphalt_texture() -> Image {
    const SIZE: usize = 1024;
    textures::tiling(SIZE, true, |x, y| {
        let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
        let (which, off) = stone(x, y, SIZE, 3.1);
        let pale = if which > 0.97 { 0.12 } else if which < 0.10 { -0.05 } else { 0.0 };
        let body = 0.385 + 0.10 * (which - 0.5) + pale;
        let patch = fbm(u * 6.0, v * 6.0, 6, 4, 34) - 0.5;
        // Fine cracks: where noise crosses its middle.
        let vein = (fbm(u * 4.0, v * 4.0, 4, 5, 35) - 0.5).abs();
        let crack = (1.0 - vein / 0.004).max(0.0) * if noise(u * 4.0, v * 4.0, 4, 36) > 0.68 { 0.12 } else { 0.0 };
        let value = body - 0.11 * off.powi(3) + 0.035 * (hash(x as i32, y as i32, 37) - 0.5) + 0.075 * patch - crack;
        [value * 1.008, value, value * 0.985, 1.0]
    })
}

pub fn paint_texture() -> Image {
    textures::tiling(256, true, |x, y| {
        let (u, v) = (x as f32 / 256.0, y as f32 / 256.0);
        let worn = ((fbm(u * 14.0, v * 14.0, 14, 4, 71) - 0.56) * 6.0).clamp(0.0, 1.0);
        let value = 0.97 - 0.20 * worn - 0.06 * hash(x as i32, y as i32, 72);
        [value, value, value, 1.0]
    })
}

/// Four metres of cast concrete: streaks, pores, a joint at the edge.
fn concrete_texture() -> Image {
    const SIZE: usize = 512;
    textures::tiling(SIZE, true, |x, y| {
        let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
        let blotch = fbm(u * 5.0, v * 5.0, 5, 5, 81) - 0.5;
        let streak = noise(u * 48.0, v * 3.0, 0, 82) - 0.5;
        let pore = if hash(x as i32 / 2, y as i32 / 2, 83) > 0.992 { 0.16 } else { 0.0 };
        let joint = if x < 4 { 0.40 } else if x < 9 { 0.07 } else { 0.0 };
        // What runs down it in the rain, and tyres that touched it: black
        // rubber at the height of a wheel (a wall is 0.225 of this high).
        let run = (fbm(u * 60.0, v * 2.0 + 0.5, 0, 3, 84) - 0.52).max(0.0) * 0.45;
        let high = v / 0.225;
        let scrape = (noise(u * 5.0, high * 26.0, 0, 85) - 0.58).max(0.0) * (noise(u * 3.0, 4.5, 3, 86) - 0.35).max(0.0) * 9.0;
        let rubber = 0.5 * scrape.min(0.5) * ((high - 0.22) * 6.0).clamp(0.0, 1.0) * ((0.66 - high) * 6.0).clamp(0.0, 1.0);
        let value = 0.84 + 0.24 * blotch + 0.07 * streak - pore - joint - run - rubber;
        [value, value * 0.995, value * 0.965, 1.0]
    })
}

/// A chain-link fence, half a metre of it: wire where alpha is 1.
fn fence_texture() -> Image {
    const SIZE: usize = 128;
    textures::tiling(SIZE, true, |x, y| {
        let (u, v) = (x as f32 / SIZE as f32 * 4.0, y as f32 / SIZE as f32 * 4.0);
        let line = |t: f32| (t - t.round()).abs();
        let wire = line(u + v).min(line(u - v)) < 0.055;
        [0.62, 0.64, 0.66, if wire { 0.95 } else { 0.0 }]
    })
}

fn walls(
    mut commands: Commands,
    circuit: Res<Circuit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let samples = &circuit.samples;
    let n = samples.len();
    let concrete = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(concrete_texture())),
        perceptual_roughness: 0.85,
        reflectance: 0.3,
        ..default()
    });
    let wire = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(fence_texture())),
        perceptual_roughness: 0.6,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let steel = materials.add(StandardMaterial { base_color: Color::srgb(0.5, 0.52, 0.55), metallic: 0.7, perceptual_roughness: 0.5, ..default() });
    let bare = srgb(0.74, 0.73, 0.70);
    let (red, white, blue) = (srgb(0.75, 0.10, 0.08), srgb(0.90, 0.90, 0.88), srgb(0.10, 0.22, 0.45));
    // The bend within 24 m either way: corners get red and white, and a
    // fence on the outside.
    let bend = |i: usize| {
        let near = (0..25).map(|d| samples[(i + n + d - 12) % n].curvature);
        near.fold(0.0f32, |m, k| if k.abs() > m.abs() { k } else { m })
    };
    let line = circuit.lines[0] as isize;

    for from in (0..n).step_by(CHUNK) {
        let (mut wall, mut posts, mut fence) = (Shape::default(), Shape::default(), Shape::default());
        for k in from..(from + CHUNK).min(n) {
            let (s, t) = (&samples[k], &samples[(k + 1) % n]);
            let tight = bend(k);
            let since = (k as isize - line + n as isize) % n as isize;
            let start = since < 130 || since > n as isize - 40;
            for side in [-1.0f32, 1.0] {
                let p = |s: &Sample, out: f32, y: f32| {
                    let edge = s.across(side * WIDTH / 2.0, 0.0);
                    // From the road's edge up; behind, down to the ground.
                    (s.pos + s.right * side * (WIDTH / 2.0 + out)).with_y(if y < 0.0 { circuit.foot(edge.y) } else { edge.y + y })
                };
                let banded = tight.abs() > 1.0 / 90.0;
                let stripe = if banded { if k / 2 % 2 == 0 { red } else { white } } else { blue };
                let h = WALL_HEIGHT;
                // Bands up the inner face, over the top and down the back.
                let bands = [
                    ((0.0, 0.0), (0.04, 0.24), bare * 0.62, bare * 0.92),
                    ((0.04, 0.24), (0.09, h - 0.27), bare * 0.95, bare),
                    ((0.09, h - 0.27), (0.12, h), stripe, stripe),
                    ((0.12, h), (0.6, h), bare * 1.05, bare),
                    ((0.6, h), (WALL_THICK, -1.0), bare * 0.95, bare * 0.6),
                ];
                for ((o0, y0), (o1, y1), c0, c1) in bands {
                    let v = |y: f32| 0.25 * if y < 0.0 { 2.0 } else { y };
                    let us = [k as f32 * STEP / 4.0, (k + 1) as f32 * STEP / 4.0];
                    let mut low = vec![(p(s, o0, y0), c0, Vec2::new(us[0], v(y0))), (p(t, o0, y0), c0, Vec2::new(us[1], v(y0)))];
                    let mut high = vec![(p(s, o1, y1), c1, Vec2::new(us[0], v(y1))), (p(t, o1, y1), c1, Vec2::new(us[1], v(y1)))];
                    if side > 0.0 {
                        // Rows run left to right as seen from the road.
                        low.reverse();
                        high.reverse();
                    }
                    wall.ribbon(&[low, high], false);
                }
                // The fence, outside corners and by the start.
                let outside = tight.abs() > 1.0 / 90.0 && tight.signum() == side;
                if start || outside {
                    let top = |s: &Sample, y: f32| p(s, 0.36, h + y);
                    let (a, b) = (top(s, 0.0), top(t, 0.0));
                    let corners = [a, b, b + Vec3::Y * 2.3, a + Vec3::Y * 2.3];
                    let normal = (s.right * -side + Vec3::Y * 0.3).normalize();
                    let first = fence.positions.len() as u32;
                    for (c, uv) in corners.into_iter().zip([(0.0, 0.0), (4.0, 0.0), (4.0, 4.6), (0.0, 4.6)]) {
                        fence.vertex(c, normal, Vec3::ONE, Vec2::from(uv));
                    }
                    fence.indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
                    if k % 2 == 0 {
                        posts.round(Transform::from_translation(a), 0.045, 0.045, 2.4, 5, Vec3::ONE);
                    }
                }
            }
        }
        commands.spawn((Name::new("Wall"), Mesh3d(meshes.add(wall.mesh())), MeshMaterial3d(concrete.clone())));
        if !fence.is_empty() {
            commands.spawn((Name::new("Fence"), Mesh3d(meshes.add(fence.mesh())), MeshMaterial3d(wire.clone()), NotShadowCaster));
            commands.spawn((Name::new("Fence posts"), Mesh3d(meshes.add(posts.mesh())), MeshMaterial3d(steel.clone())));
        }
    }
}

/// Under a road on pillars: its underside, and the pillars, except where
/// one would stand on the road below.
fn deck(mut commands: Commands, circuit: Res<Circuit>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    if circuit.track.bed != Bed::Pillars {
        return;
    }
    let samples = &circuit.samples;
    let n = samples.len();
    let material = materials.add(StandardMaterial { perceptual_roughness: 0.85, reflectance: 0.3, ..default() });
    let concrete = srgb(0.62, 0.61, 0.58);
    for from in (0..n).step_by(CHUNK) {
        let mut shape = Shape::default();
        for k in from..(from + CHUNK).min(n) {
            let (s, t) = (&samples[k], &samples[(k + 1) % n]);
            let under = |s: &Sample, side: f32| {
                let edge = s.across(side * WIDTH / 2.0, 0.0);
                (s.pos + s.right * side * (WIDTH / 2.0 + WALL_THICK)).with_y(circuit.foot(edge.y))
            };
            if under(s, 1.0).y.max(under(s, -1.0).y) > 0.0 {
                shape.quad([under(s, -1.0), under(t, -1.0), under(t, 1.0), under(s, 1.0)], concrete * 0.8);
            }
            let low = s.pos.y - 0.5 * WIDTH * s.lean.tan().abs() - DECK;
            if k % 14 == 0 && low > 1.0 {
                let clear = samples.iter().all(|o| o.pos.y > s.pos.y - 4.0 || o.pos.xz().distance(s.pos.xz()) > WIDTH / 2.0 + 3.0);
                if clear {
                    let turn = Transform::default().looking_to(s.forward, Vec3::Y).rotation;
                    let top = s.pos.y - DECK;
                    let foot = Transform::from_translation(s.pos.with_y(-0.5)).with_rotation(turn);
                    shape.round(foot, 1.25, 1.0, top + 0.3, 14, concrete);
                    let lean = Quat::from_axis_angle(s.forward, s.lean);
                    shape.cuboid(Transform::from_translation(s.pos.with_y(top - 0.2)).with_rotation(lean * turn), Vec3::new(WIDTH * 0.8, 0.9, 1.6), concrete * 0.9);
                }
            }
        }
        if !shape.is_empty() {
            commands.spawn((Name::new("Deck"), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone())));
        }
    }
}

/// Drifts slowly about where it was put.
#[derive(Component)]
struct Floats(Vec3, f32);

fn float(time: Res<Time>, mut balloons: Query<(&Floats, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (Floats(home, phase), mut tf) in &mut balloons {
        tf.translation = *home + Vec3::new((t * 0.021 + phase).sin() * 40.0, (t * 0.05 + phase * 2.0).sin() * 6.0, (t * 0.017 + phase).cos() * 40.0);
        tf.rotation = Quat::from_rotation_y(t * 0.02 + phase);
    }
}

/// A hot-air balloon in two colours, its middle at the origin.
fn balloon(colors: [Vec3; 2]) -> Shape {
    let mut shape = Shape::default();
    const GORES: usize = 16;
    const RINGS: usize = 14;
    let point = |g: usize, r: usize| {
        let (a, t) = (2.0 * PI * g as f32 / GORES as f32, r as f32 / RINGS as f32);
        let y = 9.0 - 21.0 * t;
        // Round on top, drawn in to the mouth.
        let radius = 9.0 * (PI * t.powf(0.72) * 0.93).sin().max(0.0).powf(0.8);
        (Vec3::new(a.cos() * radius, y, a.sin() * radius), Vec3::new(a.cos(), 0.9 - 1.7 * t, a.sin()).normalize())
    };
    for g in 0..GORES {
        for r in 0..RINGS {
            let color = colors[if r == 6 || r == 7 { (g + 1) % 2 } else { g % 2 }];
            let i = shape.positions.len() as u32;
            for (dg, dr) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                let (p, normal) = point(g + dg, r + dr);
                shape.vertex(p, normal, color, Vec2::ZERO);
            }
            shape.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
    }
    let wicker = srgb(0.45, 0.30, 0.15);
    shape.cuboid(Transform::from_xyz(0.0, -16.0, 0.0), Vec3::new(1.8, 1.3, 1.8), wicker);
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        shape.cuboid(Transform::from_xyz(x * 0.85, -13.7, z * 0.85), Vec3::new(0.05, 3.6, 0.05), wicker * 0.5);
    }
    shape
}

/// A stand full of people, in a frame whose x runs away from the road.
pub fn stand(shape: &mut Shape, at: Transform, length: f32, seed: u32) {
    const ROWS: i32 = 10;
    let (concrete, dark, roof) = (srgb(0.62, 0.62, 0.60), srgb(0.16, 0.18, 0.22), srgb(0.88, 0.89, 0.90));
    let put = |x: f32, y: f32, z: f32| at * Transform::from_xyz(x, y, z);
    let r = |a: i32, b: i32, c: u32| hash(a, b, seed + c);
    // The front wall, then steps.
    shape.cuboid(put(-0.2, 0.9, 0.0), Vec3::new(0.3, 1.8, length), srgb(0.12, 0.25, 0.50));
    for row in 0..ROWS {
        let (x, y) = (0.5 + 0.9 * row as f32, 1.3 + 0.45 * row as f32);
        shape.cuboid(put(x, y / 2.0, 0.0), Vec3::new(0.9, y, length), concrete * (0.8 + 0.2 * (row % 2) as f32));
        let seats = (length / 0.62) as i32;
        for k in 0..seats {
            // Aisles, and some empty seats.
            if k % 24 == 0 || r(k, row, 1) > 0.80 {
                continue;
            }
            let z = (k as f32 + 0.5) * 0.62 - length / 2.0;
            let palette = [
                srgb(0.80, 0.13, 0.10), srgb(0.92, 0.92, 0.90), srgb(0.12, 0.22, 0.52), srgb(0.95, 0.74, 0.12),
                srgb(0.14, 0.14, 0.16), srgb(0.20, 0.50, 0.32), srgb(0.55, 0.60, 0.66), srgb(0.88, 0.42, 0.12),
            ];
            let shirt = palette[(r(k, row, 2) * 7.99) as usize] * (0.75 + 0.35 * r(k, row, 3));
            let skin = srgb(0.86, 0.66, 0.52).lerp(srgb(0.36, 0.23, 0.16), r(k, row, 4).powi(2));
            let up = if r(k, row, 5) > 0.82 { 0.28 } else { 0.0 };
            let lean = 0.1 * (r(k, row, 6) - 0.5);
            shape.cuboid(put(x - 0.05, y + 0.42 + up / 2.0, z + lean), Vec3::new(0.30, 0.66 + up, 0.42), shirt);
            shape.cuboid(put(x - 0.05, y + 0.90 + up, z + lean), Vec3::new(0.20, 0.24, 0.19), skin);
        }
    }
    // The back, the roof and what holds it up.
    let (depth, top) = (0.9 * ROWS as f32, 1.3 + 0.45 * ROWS as f32);
    shape.cuboid(put(depth + 0.6, top / 2.0 + 1.6, 0.0), Vec3::new(0.25, top + 3.2, length), dark);
    let tilt = Transform::from_xyz(depth / 2.0 + 0.4, top + 3.6, 0.0).with_rotation(Quat::from_rotation_z(-0.10));
    shape.cuboid(at * tilt, Vec3::new(depth + 2.6, 0.16, length + 1.0), roof);
    shape.cuboid(at * tilt * Transform::from_xyz(-depth / 2.0 - 1.35, -0.2, 0.0), Vec3::new(0.12, 0.7, length + 1.0), srgb(0.78, 0.10, 0.08));
    let bays = (length / 9.0).ceil() as i32;
    for k in 0..=bays {
        let z = (k as f32 / bays as f32 - 0.5) * (length - 0.6);
        shape.cuboid(put(depth * 0.55, top / 2.0 + 2.3, z), Vec3::new(0.18, top + 2.6, 0.18), dark);
    }
}

/// Garages with a glass storey on top; x runs away from the road.
fn pits(solid: &mut Shape, glass: &mut Shape, at: Transform, length: f32) {
    let put = |x: f32, y: f32, z: f32| at * Transform::from_xyz(x, y, z);
    let (white, dark, blue) = (srgb(0.88, 0.88, 0.87), srgb(0.05, 0.055, 0.06), srgb(0.10, 0.22, 0.45));
    let bays = (length / 7.0) as i32;
    let bay = length / bays as f32;
    // The apron in front, the building, the overhanging roof.
    solid.cuboid(put(3.0, 0.02, 0.0), Vec3::new(9.0, 0.06, length + 14.0), srgb(0.42, 0.42, 0.43));
    solid.cuboid(put(14.0, 1.9, 0.0), Vec3::new(9.0, 3.8, length), white * 0.8);
    solid.cuboid(put(12.4, 3.95, 0.0), Vec3::new(14.0, 0.35, length + 2.0), white);
    solid.cuboid(put(5.36, 3.95, 0.0), Vec3::new(0.1, 0.5, length + 2.2), blue);
    glass.cuboid(put(13.0, 5.5, 0.0), Vec3::new(9.0, 2.8, length - 1.0), srgb(0.30, 0.38, 0.45));
    solid.cuboid(put(12.4, 7.0, 0.0), Vec3::new(13.0, 0.3, length + 1.0), white);
    // Turned to face the road.
    let facing = Quat::from_rotation_y(-FRAC_PI_2);
    for k in 0..bays {
        let z = (k as f32 + 0.5) * bay - length / 2.0;
        solid.cuboid(put(9.48, 1.55, z), Vec3::new(0.1, 3.1, bay - 1.0), dark);
        let door = [srgb(0.75, 0.10, 0.08), srgb(0.85, 0.62, 0.10), blue, srgb(0.16, 0.42, 0.28)][k as usize % 4];
        solid.cuboid(put(9.42, 3.3, z), Vec3::new(0.12, 0.7, bay - 0.8), door);
        solid.text(put(9.34, 3.3, z).with_rotation(at.rotation * facing), &format!("{}", k + 1), 0.5, white);
        solid.cuboid(put(8.5, 5.5, z + bay / 2.0), Vec3::new(0.14, 2.8, 0.14), white);
        // Tyres and a tool chest by some doors.
        if hash(k, 0, 5) > 0.4 {
            for t in 0..3 {
                solid.round(put(8.6, 0.06 + 0.27 * t as f32, z - bay * 0.33), 0.34, 0.34, 0.25, 10, srgb(0.06, 0.06, 0.065));
            }
        }
        if hash(k, 1, 5) > 0.5 {
            solid.cuboid(put(8.7, 0.55, z + bay * 0.3), Vec3::new(0.6, 1.0, 1.1), srgb(0.75, 0.12, 0.10));
        }
        // Flags on the roof.
        if k % 2 == 0 {
            solid.round(put(7.0, 7.1, z), 0.05, 0.03, 5.0, 5, white);
            let colors = [srgb(0.80, 0.12, 0.08), srgb(0.95, 0.75, 0.10), blue];
            for (s, part) in colors.into_iter().enumerate() {
                let y = 11.6 - 0.45 * s as f32;
                for (z0, z1, x0, x1) in [(0.0, 0.9, 0.0, 0.14), (0.9, 1.8, 0.14, -0.06), (1.8, 2.6, -0.06, 0.1)] {
                    let p = |z1: f32, x: f32, y: f32| at.transform_point(Vec3::new(7.0 + x, y, z + z1));
                    let face = [p(z0, x0, y), p(z1, x1, y), p(z1, x1, y + 0.45), p(z0, x0, y + 0.45)];
                    solid.quad(face, part);
                    solid.quad([face[1], face[0], face[3], face[2]], part);
                }
            }
        }
    }
}

/// A lattice beam from `a` to `b`: four bars and the zigzag between them.
fn truss(shape: &mut Shape, a: Vec3, b: Vec3, across: Vec3, up: Vec3, color: Vec3) {
    let along = (b - a).normalize();
    let bar = |shape: &mut Shape, p: Vec3, q: Vec3, thick: f32| {
        let turn = Quat::from_rotation_arc(Vec3::Y, (q - p).normalize());
        shape.cuboid(Transform::from_translation((p + q) / 2.0).with_rotation(turn), Vec3::new(thick, p.distance(q), thick), color);
    };
    let corners = [across + up, across - up, -across - up, -across + up];
    for c in corners {
        bar(shape, a + c, b + c, 0.10);
    }
    let bays = (a.distance(b) / (2.2 * up.length())).round().max(1.0) as i32;
    let step = a.distance(b) / bays as f32;
    for k in 0..bays {
        let (p, q) = (a + along * step * k as f32, a + along * step * (k + 1) as f32);
        for e in 0..4 {
            let (c, d) = (corners[e], corners[(e + 1) % 4]);
            let (c, d) = if k % 2 == 0 { (c, d) } else { (d, c) };
            bar(shape, p + c, q + d, 0.05);
        }
    }
}

fn beside(mut commands: Commands, circuit: Res<Circuit>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let samples = &circuit.samples;
    let n = samples.len();
    let painted = materials.add(StandardMaterial { perceptual_roughness: 0.65, reflectance: 0.35, ..default() });
    let glazed = materials.add(StandardMaterial { perceptual_roughness: 0.08, metallic: 0.6, ..default() });
    let glow = materials.add(StandardMaterial { emissive: LinearRgba::rgb(9.0, 8.4, 7.0), ..default() });
    let lamp = meshes.add(Cylinder::new(0.2, 0.06));
    for k in 0..5 {
        let at = beside_road(&circuit, 0.0, 0.0, 0.0) * Transform::from_xyz((k as f32 - 2.0) * 0.75, 5.95, 0.36).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
        let glass = materials.add(StandardMaterial { base_color: Color::srgb(0.06, 0.05, 0.05), perceptual_roughness: 0.3, ..default() });
        commands.spawn((StartLamp(k), Mesh3d(lamp.clone()), MeshMaterial3d(glass), at));
    }

    let mut spawn = |commands: &mut Commands, name: &str, shape: Shape, material: &Handle<StandardMaterial>| {
        commands.spawn((Name::new(name.to_string()), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone()))).id()
    };
    let (white, dark, steel) = (srgb(0.92, 0.92, 0.90), srgb(0.05, 0.06, 0.08), srgb(0.45, 0.47, 0.50));
    let (red, blue, yellow) = (srgb(0.78, 0.10, 0.07), srgb(0.10, 0.22, 0.45), srgb(0.95, 0.72, 0.08));
    // A frame whose x runs away from the road on that side.
    let outward = |metres: f32, side: f32, u: f32| {
        let mut at = beside_road(&circuit, metres, side * u, 0.0);
        if side < 0.0 {
            at.rotation *= Quat::from_rotation_y(PI);
        }
        at
    };

    for (k, &(metres, side, length)) in circuit.track.stands.iter().enumerate() {
        let mut shape = Shape::default();
        stand(&mut shape, outward(metres, side, WIDTH / 2.0 + 4.5), length, 300 + 10 * k as u32);
        spawn(&mut commands, "Stand", shape, &painted);
    }
    let (mut solid, mut glass) = (Shape::default(), Shape::default());
    pits(&mut solid, &mut glass, outward(PITS.0, -1.0, WIDTH / 2.0 + 3.0), PITS.1);
    spawn(&mut commands, "Pits", solid, &painted);
    let id = spawn(&mut commands, "Pit glass", glass, &glazed);
    commands.entity(id).insert(Glows(LinearRgba::rgb(0.42, 0.36, 0.25)));

    // The gantry over the line, its name both ways, the start lights.
    let mut gantry = Shape::default();
    let mut lamps = Shape::default();
    {
        let at = beside_road(&circuit, 0.0, 0.0, 0.0);
        let reach = WIDTH / 2.0 + WALL_THICK + 0.7;
        let p = |x: f32, y: f32| at.transform_point(Vec3::new(x, y, 0.0));
        let (x, y, z) = (at.rotation * Vec3::X * 0.35, Vec3::Y * 0.4, at.rotation * Vec3::Z * 0.35);
        for side in [-1.0, 1.0] {
            truss(&mut gantry, p(side * reach, 0.0), p(side * reach, 7.6), x, z, steel);
        }
        truss(&mut gantry, p(-reach, 7.2), p(reach, 7.2), z, y, steel);
        gantry.cuboid(at * Transform::from_xyz(0.0, 7.2, 0.0), Vec3::new(11.0, 1.7, 0.86), dark);
        for (turn, z) in [(0.0, 0.45), (PI, -0.45)] {
            let face = at * Transform::from_xyz(0.0, 7.2, z).with_rotation(Quat::from_rotation_y(turn));
            gantry.text(face, "FAHRGEFÜHL", 1.05, white);
            for side in [-1.0, 1.0] {
                gantry.cuboid(face * Transform::from_xyz(side * 5.2, 0.0, 0.0), Vec3::new(0.3, 1.7, 0.04), red);
            }
        }
        for k in 0..5 {
            let x = (k as f32 - 2.0) * 0.75;
            gantry.cuboid(at * Transform::from_xyz(x, 5.95, 0.2), Vec3::new(0.55, 0.6, 0.3), dark);
        }
    }

    // Light masts down the start straight.
    for k in 0..8 {
        let at = outward(-40.0 + 45.0 * k as f32, -1.0, WIDTH / 2.0 + if (0..4).contains(&k) { 24.0 } else { 6.0 });
        gantry.round(at, 0.22, 0.12, 17.0, 8, steel);
        let head = at * Transform::from_xyz(-0.6, 17.0, 0.0).with_rotation(Quat::from_rotation_z(0.5));
        gantry.cuboid(head, Vec3::new(0.25, 1.3, 3.0), dark);
        for z in [-1.0, 0.0, 1.0] {
            lamps.cuboid(head * Transform::from_xyz(-0.14, 0.0, z), Vec3::new(0.05, 0.9, 0.75), Vec3::ONE);
        }
    }

    // Billboards, turned a little toward the oncoming cars.
    for (k, &(metres, side, text)) in circuit.track.boards.iter().enumerate() {
        let mut at = beside_road(&circuit, metres, side * (WIDTH / 2.0 + 6.5), 0.0);
        at.rotation *= Quat::from_rotation_y(-side * 0.45);
        let wide = (letters::width(text, 1.5) + 1.6).max(8.0);
        let (back, front) = [(red, white), (dark, yellow), (white, blue), (blue, white)][k % 4];
        gantry.cuboid(at * Transform::from_xyz(0.0, 3.7, 0.0), Vec3::new(wide, 2.6, 0.25), back);
        gantry.cuboid(at * Transform::from_xyz(0.0, 2.45, 0.05), Vec3::new(wide, 0.16, 0.3), front);
        gantry.text(at * Transform::from_xyz(0.0, 3.8, 0.135), text, 1.5, front);
        for x in [-0.36, 0.36] {
            // Long legs where the ground falls away.
            let deep = if circuit.track.bed == Bed::Land { 9.0 } else { base(&circuit, metres) };
            gantry.cuboid(at * Transform::from_xyz(x * wide, 1.8 - deep / 2.0, -0.25), Vec3::new(0.2, 3.6 + deep, 0.2), steel);
        }
    }

    // Boards before the hard corners, arrows round the outside of them.
    let from_line = |i: usize| ((i + n - circuit.lines[0]) % n) as f32 * STEP;
    for i in 0..n {
        let k = samples[i].curvature;
        let straight = (1..50).all(|d| samples[(i + n - d) % n].curvature == 0.0);
        if k.abs() > 1.0 / 90.0 && straight {
            for (metres, text) in [(150.0, "150"), (100.0, "100"), (50.0, "50")] {
                for side in [-1.0, 1.0] {
                    let at = beside_road(&circuit, from_line(i) - metres, side * (WIDTH / 2.0 + WALL_THICK + 0.5), 0.0);
                    gantry.cuboid(at * Transform::from_xyz(0.0, 1.0, -0.1), Vec3::new(0.12, 2.0, 0.12), steel);
                    gantry.cuboid(at * Transform::from_xyz(0.0, 1.95, 0.0), Vec3::new(1.5, 1.0, 0.08), white);
                    gantry.text(at * Transform::from_xyz(0.0, 1.95, 0.05), text, 0.62, dark);
                }
            }
        }
        if k.abs() > 1.0 / 90.0 && i % 6 == 0 {
            let side = k.signum();
            let mut at = beside_road(&circuit, from_line(i), side * (WIDTH / 2.0 + 0.36), samples[i].across(side * WIDTH / 2.0, 0.0).y + WALL_HEIGHT - base(&circuit, from_line(i)));
            at.rotation *= Quat::from_rotation_y(-side * 0.7);
            gantry.cuboid(at * Transform::from_xyz(0.0, 0.62, 0.0), Vec3::new(1.5, 1.0, 0.07), red);
            // Two chevrons pointing the way the road goes.
            for x in [-0.32, 0.32] {
                for up in [-1.0, 1.0] {
                    let arm = Transform::from_xyz(x, 0.62 + up * 0.19, 0.045).with_rotation(Quat::from_rotation_z(-side * up * -0.75));
                    gantry.cuboid(at * arm, Vec3::new(0.56, 0.17, 0.02), white);
                }
            }
        }
    }
    spawn(&mut commands, "Signs", gantry, &painted);
    spawn(&mut commands, "Lamps", lamps, &glow);

    let (low, high) = circuit.bounds();
    let middle = ((low + high) / 2.0).extend(0.0).xzy();
    for (k, (home, colors)) in [
        (middle + Vec3::new(-260.0, 150.0, -270.0), [red, white]),
        (middle + Vec3::new(160.0, 210.0, 70.0), [blue, yellow]),
        (middle + Vec3::new(-700.0, 185.0, -30.0), [yellow, srgb(0.80, 0.35, 0.10)]),
    ]
    .into_iter()
    .enumerate()
    {
        let id = spawn(&mut commands, "Balloon", balloon(colors), &painted);
        commands.entity(id).insert((Floats(home, 2.1 * k as f32), Transform::from_translation(home)));
    }
}
