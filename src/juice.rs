//! What makes driving feel like more than numbers: skid marks, the body
//! leaning a little more than the physics does, the camera
//! shaking on knocks, and the gamepad rumbling. None of it touches the
//! physics.

use std::time::Duration;

use avian3d::prelude::LinearVelocity;
use bevy::{
    asset::RenderAssetUsages,
    ecs::entity::EntityHashMap,
    input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    bodywork::BodyLook,
    car::{CarSpec, CarState},
    circuit::{Circuit, LapTimer},
    controls::{Controls, Player},
    view::Shake,
};

pub struct JuicePlugin;

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Knocks>()
            .init_resource::<Skids>()
            .add_systems(Startup, setup)
            .add_systems(Update, (knocks, lean, skid_marks, rumble).chain().after(TransformSystems::Propagate));
    }
}

use bevy::transform::TransformSystems;

/// How hard the last knocks were, fading: for shake and rumble.
#[derive(Resource, Default)]
struct Knocks {
    seen: (u32, u32),
    /// 0 to 1, fading.
    level: f32,
    /// Riding a kerb, 0 to 1.
    kerb: f32,
}

fn knocks(
    time: Res<Time>,
    car: Single<(&CarState, &GlobalTransform, &LapTimer), With<Player>>,
    circuit: Option<Res<Circuit>>,
    mut knocks: ResMut<Knocks>,
    mut shake: ResMut<Shake>,
) {
    let dt = time.delta_secs();
    let (state, transform, timer) = *car;
    // Wheels on a kerb: a buzz to feel.
    knocks.kerb = match (circuit, timer.at) {
        (Some(circuit), Some(at)) => {
            let on = state.wheels.iter().any(|w| w.grounded && circuit.on_kerb(at, transform.transform_point(w.contact)));
            on as i32 as f32 * (state.speed.abs() / 20.0).min(1.0)
        }
        _ => 0.0,
    };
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
    // Speed, boost, hard braking and rough ground buzz.
    let braking = (-state.accel.x - 1.0).clamp(0.0, 1.0) * state.brake;
    let rough = state.wheels.iter().any(|w| w.soft) as i32 as f32 * (state.speed.abs() / 25.0).min(1.0) * 1.4;
    shake.buzz = ((state.speed.abs() - 45.0) / 35.0).clamp(0.0, 1.0) + rough + 0.6 * braking + 1.1 * knocks.kerb + state.boosting as i32 as f32 * 0.8;
}

/// The body leans and pitches with the g-forces, on top of what the
/// physics' own roll shows: degrees per g.
const LEAN_ROLL: f32 = 2.0;
const LEAN_PITCH: f32 = 1.8;

fn lean(time: Res<Time>, cars: Query<(Entity, &CarState, &Children)>, mut bodies: Query<&mut Transform, With<BodyLook>>, mut leans: Local<EntityHashMap<Vec2>>) {
    let k = 1.0 - (-8.0 * time.delta_secs()).exp();
    leans.retain(|car, _| cars.contains(*car));
    for (car, state, children) in &cars {
        let smooth = leans.entry(car).or_default();
        *smooth = smooth.lerp(state.accel, k);
        for child in children.iter() {
            if let Ok(mut transform) = bodies.get_mut(child) {
                let roll = (LEAN_ROLL * smooth.y.clamp(-3.0, 3.0)).to_radians();
                let pitch = (LEAN_PITCH * smooth.x.clamp(-3.0, 3.0)).to_radians();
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
    /// The mesh being added to: its entity, and what goes in it.
    current: Option<(Entity, Handle<Mesh>)>,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    /// Older meshes, oldest first.
    done: Vec<Entity>,
    /// Each wheel's last cross-section, while it is marking.
    last: EntityHashMap<[Option<(Vec3, Vec3, f32)>; 4]>,
}

/// Takes every mark away.
pub fn wipe(world: &mut World) {
    let Some(mut skids) = world.get_resource_mut::<Skids>() else { return };
    let mut gone = std::mem::take(&mut skids.done);
    gone.extend(skids.current.take().map(|c| c.0));
    skids.positions.clear();
    skids.colors.clear();
    skids.last.clear();
    for entity in gone {
        world.entity_mut(entity).despawn();
    }
}

/// The world has moved under everything by −`delta` (see `autobahn`): what
/// is drawn already moves as a whole, new marks start a new mesh.
pub fn shift(world: &mut World, delta: Vec3) {
    let Some(mut skids) = world.get_resource_mut::<Skids>() else { return };
    let skids = &mut *skids;
    if let Some((entity, _)) = skids.current.take() {
        skids.done.push(entity);
    }
    skids.positions.clear();
    skids.colors.clear();
    for wheel in skids.last.values_mut().flatten().flatten() {
        wheel.0 -= delta;
        wheel.1 -= delta;
    }
}

fn setup(mut skids: ResMut<Skids>, mut materials: ResMut<Assets<StandardMaterial>>) {
    skids.material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        depth_bias: 50.0,
        ..default()
    });
}

fn skid_marks(
    mut commands: Commands,
    cars: Query<(Entity, &CarSpec, &CarState, &GlobalTransform), With<LinearVelocity>>,
    mut skids: ResMut<Skids>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let skids = &mut *skids;
    let mut added = false;
    skids.last.retain(|car, _| cars.contains(*car));
    for (car, spec, state, transform) in &cars {
        let last = skids.last.entry(car).or_default();
        let up = transform.up().as_vec3();
        for i in 0..4 {
            let w = &state.wheels[i];
            let strength = w.sliding(spec).max(if state.speed.abs() > 2.0 && i >= 2 && state.rear_grip < 0.5 { 0.6 } else { 0.0 });
            if strength <= 0.05 || w.soft || state.speed.abs() < 1.0 {
                last[i] = None;
                continue;
            }
            let centre = transform.transform_point(w.contact) + up * 0.02;
            let travel = (centre - last[i].map_or(centre, |l| (l.0 + l.1) / 2.0)).normalize_or(transform.forward().as_vec3());
            let across = travel.cross(up).normalize_or_zero() * SKID_WIDTH / 2.0;
            let (a, b) = (centre - across, centre + across);
            let alpha = 0.55 * strength;
            if let Some((la, lb, lalpha)) = last[i] {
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
            last[i] = Some((a, b, alpha));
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
    let braking = (-state.accel.x / 2.5).clamp(0.0, 1.0) * state.brake;
    let weak = (slide * 0.6 + braking * 0.35 + knocks.kerb * 0.5 + (state.speed.abs() / 80.0).min(1.0) * 0.05).min(1.0);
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
