//! For the places to play in: the car's jump, and pads on the ground that
//! push it on, throw it up or fill its boost.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    car::{CarInput, CarState, drive},
    level::{Level, Part},
    shapes::{Shape, srgb},
};

/// Up from the ground, m/s; and the second press, in the air: forward, and
/// up a little again.
const JUMP: f32 = 9.0;
const DASH: (f32, f32) = (11.0, 3.5);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pad {
    /// Faster by this along the pad's −z, m/s.
    Push(f32),
    /// Up, m/s.
    Bounce(f32),
    /// Boost, a share of the most; gone for so many seconds once taken.
    Charge(f32, f32),
}

/// A pad, how far round it works (m), and how long until it does again.
#[derive(Component)]
pub struct Lies {
    pub pad: Pad,
    reach: f32,
    wait: f32,
}

/// What floats over a [`Pad::Charge`] while it is there to take.
#[derive(Component)]
struct Orb(Entity);

/// What a car has done since it was last on the ground.
#[derive(Component, Default)]
pub struct Air {
    dashed: bool,
    since: f32,
}

pub struct StuntsPlugin;

impl Plugin for StuntsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, (equip, jump, pads).chain().before(drive).after(crate::circuit::bot_drives)).add_systems(Update, orbs);
    }
}

fn equip(mut commands: Commands, cars: Query<Entity, (With<CarInput>, With<LinearVelocity>, Without<Air>)>) {
    for car in &cars {
        commands.entity(car).insert(Air::default());
    }
}

pub fn jump(time: Res<Time>, level: Option<Res<Level>>, mut cars: Query<(&mut CarInput, &CarState, &Rotation, &mut LinearVelocity, &mut Air)>) {
    let allowed = level.is_some_and(|l| l.jumps());
    for (mut input, state, rot, mut velocity, mut air) in &mut cars {
        let stands = state.wheels.iter().filter(|w| w.grounded).count() >= 2;
        air.since += time.delta_secs();
        if stands && air.since > 0.2 {
            air.dashed = false;
        }
        if !input.jump {
            continue;
        }
        input.jump = false;
        if !allowed {
            continue;
        }
        if stands && air.since > 0.2 {
            velocity.0 += rot.0 * Vec3::Y * JUMP;
            air.since = 0.0;
        } else if !air.dashed && air.since < 1.6 {
            air.dashed = true;
            let ahead = (rot.0 * Vec3::NEG_Z).with_y(0.0).normalize_or_zero();
            velocity.0 += ahead * DASH.0 + Vec3::Y * DASH.1;
        }
    }
}

fn pads(time: Res<Time>, mut pads: Query<(&mut Lies, &GlobalTransform)>, mut cars: Query<(&Position, &mut LinearVelocity, &mut CarState), With<CarInput>>) {
    let dt = time.delta_secs();
    for (mut lies, at) in &mut pads {
        if lies.wait > 0.0 {
            lies.wait -= dt;
            continue;
        }
        for (pos, mut velocity, mut state) in &mut cars {
            let off = at.affine().inverse().transform_point3(pos.0);
            if off.with_y(0.0).length() > lies.reach || !(-0.5..2.2).contains(&off.y) {
                continue;
            }
            match lies.pad {
                Pad::Push(by) => {
                    velocity.0 += at.forward() * by;
                    lies.wait = 0.8;
                }
                Pad::Bounce(up) => {
                    velocity.0.y = velocity.0.y.max(up);
                    lies.wait = 0.4;
                }
                Pad::Charge(share, pause) => {
                    if state.boost > 0.99 {
                        continue;
                    }
                    state.boost = (state.boost + share).min(1.0);
                    lies.wait = pause;
                }
            }
            break;
        }
    }
}

fn orbs(time: Res<Time>, pads: Query<&Lies>, mut orbs: Query<(&Orb, &mut Transform, &mut Visibility)>) {
    for (Orb(pad), mut transform, mut visible) in &mut orbs {
        let there = pads.get(*pad).is_ok_and(|p| p.wait <= 0.0);
        visible.set_if_neq(if there { Visibility::Inherited } else { Visibility::Hidden });
        transform.translation.y = 1.0 + 0.12 * (time.elapsed_secs() * 2.5).sin();
        transform.rotation = Quat::from_rotation_y(time.elapsed_secs() * 1.5);
    }
}

/// Looks shared by all pads of a place.
pub struct PadLook {
    paint: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
}

impl PadLook {
    pub fn new(materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            paint: materials.add(StandardMaterial { perceptual_roughness: 0.5, depth_bias: 30.0, ..default() }),
            glow: materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.75, 0.25), emissive: LinearRgba::rgb(7.0, 3.6, 0.6), ..default() }),
        }
    }

    pub fn lay(&self, commands: &mut Commands, meshes: &mut Assets<Mesh>, pad: Pad, at: Transform, reach: f32) {
        let mut shape = Shape::default();
        let flat = |x: f32, z: f32| Vec3::new(x, 0.03, z);
        match pad {
            Pad::Push(_) => {
                let (blue, light) = (srgb(0.05, 0.20, 0.55), srgb(0.35, 0.85, 1.0));
                shape.quad([flat(-reach, reach * 1.4), flat(reach, reach * 1.4), flat(reach, -reach * 1.4), flat(-reach, -reach * 1.4)], blue);
                for k in 0..3 {
                    let z = reach * (0.8 - 0.85 * k as f32);
                    let up = |x: f32, z: f32| flat(x, z) + Vec3::Y * 0.01;
                    let (w, d) = (reach * 0.8, reach * 0.35);
                    shape.quad([up(-w, z + d), up(0.0, z), up(0.0, z - d), up(-w, z)], light);
                    shape.quad([up(0.0, z), up(w, z + d), up(w, z), up(0.0, z - d)], light);
                }
            }
            Pad::Bounce(_) => {
                shape.round(Transform::from_xyz(0.0, 0.0, 0.0), reach, reach, 0.03, 28, srgb(0.95, 0.45, 0.05));
                shape.round(Transform::from_xyz(0.0, 0.0, 0.0), reach * 0.7, reach * 0.7, 0.04, 28, srgb(0.98, 0.92, 0.80));
                shape.round(Transform::from_xyz(0.0, 0.0, 0.0), reach * 0.4, reach * 0.4, 0.05, 28, srgb(0.95, 0.45, 0.05));
            }
            Pad::Charge(..) => {
                shape.round(Transform::default(), 1.5, 1.4, 0.05, 24, srgb(0.12, 0.13, 0.16));
                shape.round(Transform::default(), 1.0, 1.0, 0.07, 24, srgb(0.95, 0.70, 0.20));
            }
        }
        let base = commands.spawn((Part, Lies { pad, reach, wait: 0.0 }, Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(self.paint.clone()), at)).id();
        if let Pad::Charge(share, _) = pad {
            let size = if share > 0.5 { 0.62 } else { 0.30 };
            let orb = commands.spawn((Orb(base), Mesh3d(meshes.add(Sphere::new(size).mesh().ico(3).unwrap())), MeshMaterial3d(self.glow.clone()), Transform::from_xyz(0.0, 1.0, 0.0))).id();
            commands.entity(base).add_child(orb);
        }
    }
}
