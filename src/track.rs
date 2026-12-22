//! The test ground: a large flat proving ground with a runway along −z, a
//! wall to scrape, a slalom, a skidpad circle of cones, bumps and a jump.
//!
//! Every piece is a [`Piece`]: its collider comes from the same shape as
//! its mesh. The physics side spawns here; [`TrackVisuals`] gives the
//! pieces meshes and materials when there is a window to draw them in.

use std::{collections::HashMap, f32::consts::{FRAC_PI_2, TAU}};

use avian3d::prelude::*;
use bevy::{math::Affine2, prelude::*};

use crate::{car::Layer, scenery::{APRON, Flats}, shapes::{Shape, srgb}, textures};

/// Half the side of the ground slab, m.
pub const GROUND_HALF: f32 = 2000.0;

#[derive(Component, Clone, Copy, Debug)]
pub enum Piece {
    /// Whether some of it is paved.
    Ground { paved: bool },
    /// Full size.
    Box { size: Vec3, color: Color },
    /// Lying across the road (axis along x): a bump.
    Hump { radius: f32, width: f32 },
    Cone,
    Ball { radius: f32, color: Color },
    /// Standing on end: a barrel.
    Drum { radius: f32, height: f32, color: Color },
    /// For bowling.
    Pin { radius: f32, height: f32 },
    /// Paint on the ground: no collider.
    Paint { size: Vec2 },
}

pub fn spawn_ground(commands: &mut Commands, paved: bool) {
    commands.spawn((
        Name::new("Ground"),
        Piece::Ground { paved },
        RigidBody::Static,
        Collider::cuboid(2.0 * GROUND_HALF, 1.0, 2.0 * GROUND_HALF),
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        Transform::from_xyz(0.0, -0.5, 0.0),
    ));
}

pub fn solid(commands: &mut Commands, piece: Piece, collider: Collider, transform: Transform) {
    commands.spawn((
        piece,
        RigidBody::Static,
        collider,
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        transform,
    ));
}

pub fn block(commands: &mut Commands, size: Vec3, color: Color, transform: Transform) {
    solid(commands, Piece::Box { size, color }, Collider::cuboid(size.x, size.y, size.z), transform);
}

fn cone(commands: &mut Commands, at: Vec2) {
    commands.spawn((
        Piece::Cone,
        RigidBody::Dynamic,
        Collider::cone(0.2, 0.7),
        Mass(4.0),
        CollisionLayers::new(Layer::Prop, LayerMask::ALL),
        Transform::from_xyz(at.x, 0.35, at.y),
    ));
}

fn paint(commands: &mut Commands, size: Vec2, at: Vec2) {
    commands.spawn((Piece::Paint { size }, Transform::from_xyz(at.x, 0.01, at.y)));
}

/// A thing that can be knocked about: its collider, and its mass in kg.
pub fn loose(commands: &mut Commands, piece: Piece, collider: Collider, mass: f32, at: Transform) -> Entity {
    commands
        .spawn((piece, RigidBody::Dynamic, collider, Mass(mass), CollisionLayers::new(Layer::Prop, LayerMask::ALL), Friction::new(0.6), at))
        .id()
}

/// A shape to be drawn, on whatever it is put: becomes a mesh when there is
/// a window.
#[derive(Component)]
pub struct Drawn(pub Shape);

fn draw(mut commands: Commands, mut drawn: Query<(Entity, &mut Drawn)>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut plain: Local<Option<Handle<StandardMaterial>>>) {
    for (entity, mut shape) in &mut drawn {
        let mesh = std::mem::take(&mut shape.0).mesh();
        // Shapes made of single faces show both sides.
        let material = plain
            .get_or_insert_with(|| materials.add(StandardMaterial { perceptual_roughness: 0.7, reflectance: 0.35, double_sided: true, cull_mode: None, ..default() }))
            .clone();
        commands.entity(entity).insert((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material))).remove::<Drawn>();
    }
}

/// A cheap repeatable hash, so the scenery is the same every run.
fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

pub fn spawn_features(commands: &mut Commands) {
    let concrete = Color::srgb(0.62, 0.62, 0.6);
    let white = Color::srgb(0.9, 0.9, 0.88);
    let red = Color::srgb(0.75, 0.12, 0.1);

    // The runway: center line and edge lines, 1.2 km along −z.
    for k in 0..120 {
        let z = -10.0 * k as f32 - 5.0;
        paint(commands, Vec2::new(0.25, 4.0), Vec2::new(0.0, z));
    }
    paint(commands, Vec2::new(0.3, 1200.0), Vec2::new(-9.0, -600.0));
    paint(commands, Vec2::new(0.3, 1200.0), Vec2::new(9.0, -600.0));
    // Braking boards: every 25 m from 1000 m on.
    for k in 0..8 {
        let z = -1000.0 - 25.0 * k as f32;
        block(commands, Vec3::new(0.6, 1.2, 0.1), if k % 2 == 0 { red } else { white }, Transform::from_xyz(-11.0, 0.6, z));
        paint(commands, Vec2::new(18.0, 0.4), Vec2::new(0.0, z));
    }

    // A long wall on the left of the runway, to scrape along.
    block(commands, Vec3::new(0.6, 1.0, 600.0), concrete, Transform::from_xyz(-14.0, 0.5, -400.0));

    // Pillars along the runway: something to see speed against.
    for k in 0..40 {
        let z = -30.0 * k as f32;
        for side in [-1.0, 1.0] {
            let h = 3.0 + 10.0 * hash(k * 2 + (side > 0.0) as u32);
            let color = Color::srgb(0.34, 0.37, 0.42).mix(&Color::srgb(0.62, 0.63, 0.62), hash(k + 7));
            block(commands, Vec3::new(1.5, h, 1.5), color, Transform::from_xyz(side * 30.0, h / 2.0, z - 15.0));
        }
    }

    // Slalom right of the runway: cones every 18 m.
    for k in 0..12 {
        cone(commands, Vec2::new(45.0, -60.0 - 18.0 * k as f32));
    }

    // Skidpad: a circle of cones, 40 m radius, to the right of the start.
    let center = Vec2::new(110.0, -80.0);
    for k in 0..36 {
        let a = TAU * k as f32 / 36.0;
        cone(commands, center + 40.0 * Vec2::new(a.cos(), a.sin()));
    }
    paint(commands, Vec2::new(1.0, 1.0), center);

    // Bumps: humps across a lane on the left, getting taller.
    for k in 0..10 {
        let radius = 4.0;
        let height = 0.08 + 0.025 * k as f32;
        let z = -60.0 - 14.0 * k as f32;
        solid(
            commands,
            Piece::Hump { radius, width: 10.0 },
            Collider::cylinder(radius, 10.0),
            Transform::from_xyz(-60.0, height - radius, z).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
        );
    }

    // A jump on the far left: a 12° ramp, then flat to land on.
    let angle = 12f32.to_radians();
    let (length, thick) = (16.0, 0.4);
    let y = 0.5 * length * angle.sin() - 0.5 * thick * angle.cos();
    block(
        commands,
        Vec3::new(10.0, thick, length),
        Color::srgb(0.85, 0.6, 0.15),
        Transform::from_xyz(-110.0, y, -120.0).with_rotation(Quat::from_rotation_x(angle)),
    );
}

/// Meshes and materials for the pieces.
pub struct TrackVisuals;

impl Plugin for TrackVisuals {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (dress, draw));
    }
}

fn dress(
    mut commands: Commands,
    pieces: Query<(Entity, &Piece), Added<Piece>>,
    flats: Option<Res<Flats>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut cone_look: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
    mut paint_look: Local<Option<Handle<StandardMaterial>>>,
    mut known: Local<HashMap<String, (Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    for (entity, piece) in &pieces {
        // The same look for the same piece: a hundred bricks are one draw.
        let kind = format!("{piece:?}");
        if let Some((mesh, material)) = known.get(&kind) {
            commands.entity(entity).insert((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));
            continue;
        }
        let (mesh, material) = match *piece {
            Piece::Ground { paved: false } => {
                commands.entity(entity).insert(Visibility::default());
                continue;
            }
            Piece::Ground { .. } => {
                // Only the proving ground is paved; the land around it is
                // `scenery`'s, with a hole left for this.
                let pad = flats.as_ref().and_then(|f| f.paved).unwrap_or(APRON);
                let (size, middle) = (pad.1 - pad.0, (pad.0 + pad.1) / 2.0);
                let material = materials.add(StandardMaterial {
                    base_color_texture: Some(images.add(grid_texture())),
                    perceptual_roughness: 0.9,
                    uv_transform: Affine2::from_scale(size / 10.0),
                    ..default()
                });
                let mesh = meshes.add(Plane3d::default().mesh().size(size.x, size.y));
                // The collider's centre is half a metre down; the plane sits on top.
                commands.entity(entity).insert(Visibility::default()).with_child((Mesh3d(mesh), MeshMaterial3d(material), Transform::from_xyz(middle.x, 0.5, middle.y)));
                continue;
            }
            Piece::Box { size, color } => (
                meshes.add(Cuboid::from_size(size)),
                materials.add(StandardMaterial { base_color: color, perceptual_roughness: 0.8, ..default() }),
            ),
            Piece::Hump { radius, width } => (
                meshes.add(Cylinder::new(radius, width).mesh().resolution(96)),
                materials.add(StandardMaterial { base_color: Color::srgb(0.45, 0.45, 0.47), perceptual_roughness: 0.9, ..default() }),
            ),
            Piece::Ball { radius, color } => (
                meshes.add(football(radius, color)),
                materials.add(StandardMaterial { perceptual_roughness: 0.45, ..default() }),
            ),
            Piece::Drum { radius, height, color } => {
                let c = color.to_linear();
                let color = Vec3::new(c.red, c.green, c.blue);
                let mut shape = Shape::default();
                let foot = |y: f32| Transform::from_xyz(0.0, y - height / 2.0, 0.0);
                shape.round(foot(0.0), radius, radius, height, 18, color);
                for y in [0.02, 0.33, 0.64, 0.94] {
                    shape.round(foot(y * height), radius * 1.04, radius * 1.04, 0.04 * height, 18, color * 0.6);
                }
                (meshes.add(shape.mesh()), materials.add(StandardMaterial { perceptual_roughness: 0.5, ..default() }))
            }
            Piece::Pin { radius, height } => {
                let mut shape = Shape::default();
                let (white, red) = (srgb(0.95, 0.94, 0.90), srgb(0.80, 0.08, 0.06));
                // Radii up the pin, as shares.
                let rings = [(0.0, 0.55), (0.12, 0.82), (0.30, 1.0), (0.45, 0.85), (0.62, 0.44), (0.68, 0.38), (0.74, 0.40), (0.86, 0.52), (0.95, 0.38), (1.0, 0.12)];
                for pair in rings.windows(2) {
                    let ((y0, r0), (y1, r1)) = (pair[0], pair[1]);
                    let color = if (0.60..0.73).contains(&y0) { red } else { white };
                    shape.round(Transform::from_xyz(0.0, (y0 - 0.5) * height, 0.0), r0 * radius, r1 * radius, (y1 - y0) * height, 18, color);
                }
                (meshes.add(shape.mesh()), materials.add(StandardMaterial { perceptual_roughness: 0.3, ..default() }))
            }
            Piece::Cone => cone_look
                .get_or_insert_with(|| {
                    (
                        meshes.add(Cone::new(0.2, 0.7)),
                        materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.35, 0.05), ..default() }),
                    )
                })
                .clone(),
            Piece::Paint { size } => {
                let material = paint_look
                    .get_or_insert_with(|| {
                        materials.add(StandardMaterial { base_color: Color::srgb(0.85, 0.85, 0.8), perceptual_roughness: 0.7, ..default() })
                    })
                    .clone();
                (meshes.add(Plane3d::default().mesh().size(size.x, size.y)), material)
            }
        };
        known.insert(kind, (mesh.clone(), material.clone()));
        commands.entity(entity).insert((Mesh3d(mesh), MeshMaterial3d(material)));
    }
}

/// A ball in two colours, so it can be seen to roll.
fn football(radius: f32, color: Color) -> Mesh {
    const SIDES: u32 = 32;
    const RINGS: u32 = 18;
    let c = color.to_linear();
    let (light, dark) = (Vec3::splat(0.86), Vec3::new(c.red, c.green, c.blue));
    let mut shape = Shape::default();
    let on = |r: u32, s: u32| {
        let (y, out) = (std::f32::consts::PI * r as f32 / RINGS as f32).sin_cos();
        let (sin, cos) = (TAU * s as f32 / SIDES as f32).sin_cos();
        Vec3::new(cos * y, out, sin * y)
    };
    for r in 0..RINGS {
        for s in 0..SIDES {
            let color = if (r / 3 + s / 4) % 2 == 0 { light } else { dark };
            let i = shape.positions.len() as u32;
            for p in [on(r, s), on(r, s + 1), on(r + 1, s + 1), on(r + 1, s)] {
                shape.vertex(p * radius, p, color, Vec2::ZERO);
            }
            shape.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
    }
    shape.mesh()
}

/// One 10 m tile of asphalt-grey with a line on two edges.
fn grid_texture() -> Image {
    textures::tiling(256, true, |x, y| {
        let v = if x < 3 || y < 3 {
            0.59
        } else if x % 64 < 1 || y % 64 < 1 {
            0.36
        } else {
            0.305 + 0.04 * (textures::hash(x as i32, y as i32, 0) - 0.5)
        };
        [v, v, v + 0.012, 1.0]
    })
}
