//! What makes driving feel like more than numbers: skid marks, tyre smoke,
//! the body leaning a little more than the physics does, the camera
//! shaking on knocks, and the gamepad rumbling. None of it touches the
//! physics.

use std::time::Duration;

use bevy::{
    asset::RenderAssetUsages,
    input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    bodywork::BodyLook,
    car::{CarSpec, CarState},
    controls::{Controls, Player},
    view::Shake,
};

pub struct JuicePlugin;

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Knocks>()
            .init_resource::<Skids>()
            .add_systems(Startup, setup)
            .add_systems(Update, (knocks, lean, skid_marks, smoke, rumble).chain().after(TransformSystems::Propagate));
    }
}

use bevy::transform::TransformSystems;

/// How hard the last knocks were, fading: for shake and rumble.
#[derive(Resource, Default)]
struct Knocks {
    seen: (u32, u32),
    /// 0 to 1, fading.
    level: f32,
}

fn knocks(time: Res<Time>, car: Single<&CarState, With<Player>>, mut knocks: ResMut<Knocks>, mut shake: ResMut<Shake>) {
    let dt = time.delta_secs();
    let state = *car;
    let mut hit = 0.0f32;
    if state.thumps != knocks.seen.0 {
        hit = hit.max((state.thump / 8.0).min(0.7));
    }
    if state.wall_hits != knocks.seen.1 {
        hit = hit.max((state.wall_hit / 10.0).clamp(0.2, 0.9));
    }
    knocks.seen = (state.thumps, state.wall_hits);
    knocks.level = (knocks.level * (-6.0 * dt).exp()).max(hit);
    shake.trauma = (shake.trauma - 1.4 * dt).max(0.0).max(hit).min(1.0);
    shake.buzz = ((state.speed.abs() - 45.0) / 35.0).clamp(0.0, 1.0);
}

/// The body leans and pitches with the g-forces, on top of what the
/// physics' own roll shows: degrees per g.
const LEAN_ROLL: f32 = 2.5;
const LEAN_PITCH: f32 = 1.5;

fn lean(time: Res<Time>, cars: Query<(&CarState, &Children)>, mut bodies: Query<&mut Transform, With<BodyLook>>, mut smooth: Local<Vec2>) {
    let k = 1.0 - (-8.0 * time.delta_secs()).exp();
    for (state, children) in &cars {
        *smooth = smooth.lerp(state.accel, k);
        for child in children.iter() {
            if let Ok(mut transform) = bodies.get_mut(child) {
                let roll = (LEAN_ROLL * smooth.y.clamp(-2.0, 2.0)).to_radians();
                let pitch = (LEAN_PITCH * smooth.x.clamp(-2.0, 2.0)).to_radians();
                transform.rotation = Quat::from_rotation_z(roll) * Quat::from_rotation_x(pitch);
            }
        }
    }
}

/// Quads a skid mark mesh holds before a new one starts, and how many
/// meshes are kept: the oldest marks go first.
const SKID_CHUNK: usize = 400;
const SKID_CHUNKS: usize = 30;
const SKID_WIDTH: f32 = 0.24;

#[derive(Resource, Default)]
struct Skids {
    material: Handle<StandardMaterial>,
    smoke: Vec<Handle<StandardMaterial>>,
    puff: Handle<Mesh>,
    /// The mesh being added to: its entity, and what goes in it.
    current: Option<(Entity, Handle<Mesh>)>,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    /// Older meshes, oldest first.
    done: Vec<Entity>,
    /// Each wheel's last cross-section, while it is marking.
    last: [Option<(Vec3, Vec3, f32)>; 4],
    /// Smoke to emit, carried between frames.
    owed: [f32; 4],
    puffs: usize,
}

fn setup(mut skids: ResMut<Skids>, mut materials: ResMut<Assets<StandardMaterial>>, mut meshes: ResMut<Assets<Mesh>>) {
    skids.material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        depth_bias: 50.0,
        ..default()
    });
    // Smoke thins as it ages: a material per step of that.
    skids.smoke = (0..8)
        .map(|k| {
            let alpha = 0.32 * (1.0 - k as f32 / 8.0);
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.86, 0.86, 0.84, alpha),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            })
        })
        .collect();
    skids.puff = meshes.add(Sphere::new(0.5).mesh().ico(2).unwrap());
}


fn skid_marks(
    mut commands: Commands,
    cars: Query<(&CarSpec, &CarState, &GlobalTransform)>,
    mut skids: ResMut<Skids>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let skids = &mut *skids;
    let mut added = false;
    for (spec, state, transform) in &cars {
        let up = transform.up().as_vec3();
        for i in 0..4 {
            let w = &state.wheels[i];
            let strength = w.sliding(spec).max(if state.speed.abs() > 2.0 && i >= 2 && state.rear_grip < 0.5 { 0.6 } else { 0.0 });
            if strength <= 0.05 || state.speed.abs() < 1.0 {
                skids.last[i] = None;
                continue;
            }
            let centre = transform.transform_point(w.contact) + up * 0.02;
            let travel = (centre - skids.last[i].map_or(centre, |l| (l.0 + l.1) / 2.0)).normalize_or(transform.forward().as_vec3());
            let across = travel.cross(up).normalize_or_zero() * SKID_WIDTH / 2.0;
            let (a, b) = (centre - across, centre + across);
            let alpha = 0.55 * strength;
            if let Some((la, lb, lalpha)) = skids.last[i] {
                // Skip a frame's worth that is too short to see.
                if (centre - (la + lb) / 2.0).length() < 0.15 {
                    continue;
                }
                for (p, alpha) in [(la, lalpha), (lb, lalpha), (a, alpha), (b, alpha)] {
                    skids.positions.push(p.to_array());
                    skids.colors.push([0.02, 0.02, 0.02, alpha]);
                }
                added = true;
            }
            skids.last[i] = Some((a, b, alpha));
        }
    }
    if !added {
        return;
    }
    let quads = skids.positions.len() / 4;
    let indices: Vec<u32> = (0..quads as u32).flat_map(|q| [4 * q, 4 * q + 1, 4 * q + 2, 4 * q + 1, 4 * q + 3, 4 * q + 2]).collect();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, skids.positions.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; skids.positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, skids.colors.clone())
        .with_inserted_indices(Indices::U32(indices));
    match &skids.current {
        Some((_, handle)) => {
            let _ = meshes.insert(handle.id(), mesh);
        }
        None => {
            let handle = meshes.add(mesh);
            let entity = commands.spawn((Mesh3d(handle.clone()), MeshMaterial3d(skids.material.clone()), Transform::default())).id();
            skids.current = Some((entity, handle));
        }
    }
    if quads >= SKID_CHUNK {
        if let Some((entity, _)) = skids.current.take() {
            skids.done.push(entity);
        }
        skids.positions.clear();
        skids.colors.clear();
        if skids.done.len() > SKID_CHUNKS {
            let oldest = skids.done.remove(0);
            commands.entity(oldest).despawn();
        }
    }
}

#[derive(Component)]
struct Puff {
    age: f32,
    life: f32,
    velocity: Vec3,
}

const MAX_PUFFS: usize = 260;

fn smoke(
    time: Res<Time>,
    mut commands: Commands,
    cars: Query<(&CarSpec, &CarState, &GlobalTransform, &avian3d::prelude::LinearVelocity)>,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform, &mut MeshMaterial3d<StandardMaterial>)>,
    mut skids: ResMut<Skids>,
    mut seed: Local<u32>,
) {
    let dt = time.delta_secs();
    let mut random = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / 16_777_216.0
    };
    for (entity, mut puff, mut transform, mut material) in &mut puffs {
        puff.age += dt;
        if puff.age >= puff.life {
            commands.entity(entity).despawn();
            skids.puffs = skids.puffs.saturating_sub(1);
            continue;
        }
        let t = puff.age / puff.life;
        puff.velocity *= (-2.0 * dt).exp();
        transform.translation += (puff.velocity + Vec3::Y * 0.5) * dt;
        transform.scale = Vec3::splat(0.5 + 2.6 * t.sqrt());
        let step = ((t * skids.smoke.len() as f32) as usize).min(skids.smoke.len() - 1);
        if material.0 != skids.smoke[step] {
            material.0 = skids.smoke[step].clone();
        }
    }
    for (spec, state, transform, velocity) in &cars {
        for i in 0..4 {
            let strength = state.wheels[i].sliding(spec);
            if strength < 0.3 || state.speed.abs() < 3.0 {
                skids.owed[i] = 0.0;
                continue;
            }
            skids.owed[i] += dt * 28.0 * strength;
            while skids.owed[i] >= 1.0 && skids.puffs < MAX_PUFFS {
                skids.owed[i] -= 1.0;
                skids.puffs += 1;
                let at = transform.transform_point(state.wheels[i].contact) + Vec3::Y * 0.3;
                let jitter = Vec3::new(random() - 0.5, random() * 0.5, random() - 0.5);
                commands.spawn((
                    Puff { age: 0.0, life: 1.2 + 0.8 * random(), velocity: velocity.0 * 0.35 + jitter * 2.0 },
                    Mesh3d(skids.puff.clone()),
                    MeshMaterial3d(skids.smoke[0].clone()),
                    Transform::from_translation(at).with_scale(Vec3::splat(0.5)),
                ));
            }
        }
    }
}

/// The first gamepad rumbles with sliding tyres (the light motor) and
/// knocks (the heavy one), while it is what the player drives with.
fn rumble(
    time: Res<Time>,
    controls: Res<Controls>,
    car: Single<(&CarSpec, &CarState), With<Player>>,
    knocks: Res<Knocks>,
    gamepads: Query<Entity, With<Gamepad>>,
    mut requests: MessageWriter<GamepadRumbleRequest>,
    mut next: Local<f32>,
) {
    let Some(gamepad) = gamepads.iter().next() else { return };
    let now = time.elapsed_secs();
    if !controls.gamepad || now < *next {
        return;
    }
    *next = now + 0.05;
    let (spec, state) = *car;
    let slide = state.wheels.iter().map(|w| w.sliding(spec)).fold(0.0, f32::max);
    let weak = (slide * 0.6 + (state.speed.abs() / 80.0).min(1.0) * 0.05).min(1.0);
    let strong = knocks.level.min(1.0);
    if weak < 0.02 && strong < 0.02 {
        return;
    }
    requests.write(GamepadRumbleRequest::Add {
        gamepad,
        duration: Duration::from_millis(70),
        intensity: GamepadRumbleIntensity { strong_motor: strong, weak_motor: weak },
    });
}
