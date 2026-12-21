//! The test ground: a large flat proving ground with a runway along −z, a
//! wall to scrape, a slalom, a skidpad circle of cones, bumps and a jump.
//!
//! Every piece is a [`Piece`]: its collider comes from the same shape as
//! its mesh. The physics side spawns here; [`TrackVisuals`] gives the
//! pieces meshes and materials when there is a window to draw them in.

use std::f32::consts::{FRAC_PI_2, TAU};

use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::car::Layer;

/// Half the side of the ground slab, m.
pub const GROUND_HALF: f32 = 2000.0;

#[derive(Component, Clone, Copy)]
pub enum Piece {
    Ground,
    /// Full size.
    Box { size: Vec3, color: Color },
    /// Lying across the road (axis along x): a bump.
    Hump { radius: f32, width: f32 },
    Cone,
    /// Paint on the ground: no collider.
    Paint { size: Vec2 },
}

pub fn spawn_ground(commands: &mut Commands) {
    commands.spawn((
        Name::new("Ground"),
        Piece::Ground,
        RigidBody::Static,
        Collider::cuboid(2.0 * GROUND_HALF, 1.0, 2.0 * GROUND_HALF),
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        Transform::from_xyz(0.0, -0.5, 0.0),
    ));
}

fn solid(commands: &mut Commands, piece: Piece, collider: Collider, transform: Transform) {
    commands.spawn((
        piece,
        RigidBody::Static,
        collider,
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        transform,
    ));
}

fn block(commands: &mut Commands, size: Vec3, color: Color, transform: Transform) {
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
            let color = Color::srgb(0.3 + 0.2 * hash(k + 7), 0.35, 0.42);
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
        app.add_systems(Update, dress);
    }
}

fn dress(
    mut commands: Commands,
    pieces: Query<(Entity, &Piece), Added<Piece>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut cone_look: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
    mut paint_look: Local<Option<Handle<StandardMaterial>>>,
) {
    for (entity, piece) in &pieces {
        let (mesh, material) = match *piece {
            Piece::Ground => {
                let material = materials.add(StandardMaterial {
                    base_color_texture: Some(images.add(grid_texture())),
                    perceptual_roughness: 0.9,
                    uv_transform: Affine2::from_scale(Vec2::splat(2.0 * GROUND_HALF / 10.0)),
                    ..default()
                });
                let mesh = meshes.add(Plane3d::default().mesh().size(2.0 * GROUND_HALF, 2.0 * GROUND_HALF));
                // The collider's centre is half a metre down; the plane sits on top.
                commands.entity(entity).insert(Visibility::default()).with_child((Mesh3d(mesh), MeshMaterial3d(material), Transform::from_xyz(0.0, 0.5, 0.0)));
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
        commands.entity(entity).insert((Mesh3d(mesh), MeshMaterial3d(material)));
    }
}

/// One 10 m tile of asphalt-grey with a line on two edges, with its whole
/// mip chain so the grid doesn't shimmer in the distance.
fn grid_texture() -> Image {
    const SIZE: usize = 256;
    let mut level = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let line = x < 3 || y < 3;
            let fine = (x % 64 < 1) || (y % 64 < 1);
            let speck = (hash((x * 7919 + y * 104729) as u32) - 0.5) * 10.0;
            let v = if line { 150.0 } else if fine { 92.0 } else { 78.0 + speck };
            let i = (y * SIZE + x) * 4;
            level[i] = v as u8;
            level[i + 1] = v as u8;
            level[i + 2] = (v + 3.0) as u8;
            level[i + 3] = 255;
        }
    }
    let first = level.clone();
    let mut data = level.clone();
    let mut size = SIZE;
    let mut levels = 1;
    while size > 1 {
        let half = size / 2;
        let mut next = vec![0u8; half * half * 4];
        for y in 0..half {
            for x in 0..half {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| level[((2 * y + dy) * size + 2 * x + dx) * 4 + c] as u32;
                    next[(y * half + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
                }
            }
        }
        data.extend_from_slice(&next);
        level = next;
        size = half;
        levels += 1;
    }
    let mut image = Image::new(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        first,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    image
}
