//! A yard of ramps and things to knock about: a jump over buses, a big
//! ski-jump, a loop, a half-pipe, bricks, crates, dominoes, bowling, giant
//! balls, wrecking balls and a turnstile. "Restart" in the pause puts
//! everything back up.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    car::Layer,
    level::{self, Build, Level},
    shapes::{Shape, srgb},
    stunts::{Pad, PadLook},
    track::{Drawn, Piece, block, loose},
};

/// Paved: x and z from and to, on the land's cell borders.
pub const PAD: (Vec2, Vec2) = (Vec2::new(-250.0, -250.0), Vec2::new(250.0, 250.0));
pub const START: Transform = Transform::from_xyz(0.0, 0.8, 225.0);

pub struct PlaygroundPlugin;

impl Plugin for PlaygroundPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Build, (|mut commands: Commands| spawn(&mut commands), lay_pads).run_if(level::at(Level::Playground)))
            .add_systems(FixedUpdate, swing)
            .add_systems(Update, notes.run_if(level::at(Level::Playground).and_then(resource_exists::<crate::game::Game>)));
    }
}

fn notes(mut notes: ResMut<crate::hud::Notes>) {
    if notes.0.len() != 2 {
        notes.0 = vec!["playground".into(), "F jump, twice: dash".into()];
    }
}

/// A ball on a chain, going to and fro across x.
#[derive(Component)]
struct Swing {
    pivot: Vec3,
    chain: f32,
    phase: f32,
}

impl Swing {
    fn angle(&self, t: f32) -> f32 {
        0.95 * (1.25 * t + self.phase).sin()
    }

    fn at(&self, t: f32) -> Vec3 {
        let (sin, cos) = self.angle(t).sin_cos();
        self.pivot + Vec3::new(sin, -cos, 0.0) * self.chain
    }
}

fn swing(time: Res<Time>, mut balls: Query<(&Swing, &Position, &mut LinearVelocity, &mut Rotation)>) {
    let dt = time.delta_secs().max(1e-4);
    for (swing, pos, mut velocity, mut rotation) in &mut balls {
        velocity.0 = ((swing.at(time.elapsed_secs()) - pos.0) / dt).clamp_length_max(30.0);
        rotation.0 = Quat::from_rotation_z(swing.angle(time.elapsed_secs()));
    }
}

/// Something solid, seen as it is: every face of the shape collides.
fn build(commands: &mut Commands, name: &'static str, shape: Shape, at: Transform) {
    let corners = shape.positions.iter().map(|p| Vec3::from_array(*p)).collect();
    let faces = shape.indices.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
    commands.spawn((
        Name::new(name),
        RigidBody::Static,
        Collider::trimesh_with_config(corners, faces, TrimeshFlags::FIX_INTERNAL_EDGES | TrimeshFlags::MERGE_DUPLICATE_VERTICES),
        CollisionLayers::new(Layer::Static, LayerMask::ALL),
        Friction::new(0.05),
        Drawn(shape),
        at,
    ));
}

/// A ramp up along −z from the origin: how wide, long and high, and how
/// much it steepens (1: not at all). Striped at its edges.
fn ramp(wide: f32, long: f32, high: f32, power: f32, color: Vec3) -> Shape {
    let mut shape = Shape::default();
    let n = if power == 1.0 { 1 } else { 24 };
    let y = |t: f32| high * t.powf(power);
    let half = wide / 2.0;
    for k in 0..n {
        let (a, b) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
        let p = |x: f32, t: f32| Vec3::new(x, y(t), -long * t);
        let g = |x: f32, t: f32| Vec3::new(x, -0.3, -long * t);
        let edge = half - 0.7;
        let stripe = if k % 2 == 0 { srgb(0.95, 0.90, 0.85) } else { srgb(0.80, 0.10, 0.07) };
        for (x0, x1, c) in [(-half, -edge, stripe), (-edge, edge, color), (edge, half, stripe)] {
            shape.quad([p(x0, a), p(x1, a), p(x1, b), p(x0, b)], c);
        }
        shape.quad([g(half, a), g(half, b), p(half, b), p(half, a)], color * 0.6);
        shape.quad([g(-half, b), g(-half, a), p(-half, a), p(-half, b)], color * 0.6);
    }
    let (top, foot) = (Vec3::new(0.0, high, -long), Vec3::new(0.0, -0.3, -long));
    let x = Vec3::X * half;
    shape.quad([foot + x, foot - x, top - x, top + x], color * 0.5);
    shape
}

/// The loop's radius, how wide it is, and how far it shifts to the side on
/// the way round, m.
const LOOP: (f32, f32, f32) = (10.0, 7.0, 8.5);
const LOOP_AT: Vec3 = Vec3::new(84.0, 0.0, 60.0);

/// A loop, driven along −z. It is wound evenly round a cylinder: what is
/// straight on there is a helix, so a car goes round with the wheel held
/// still. The cylinder lies askew by just that much, that the way in points
/// along −z, and so the way out does as well.
fn looping() -> Shape {
    const N: usize = 96;
    let (radius, wide, shift) = LOOP;
    let mut shape = Shape::default();
    let askew = Quat::from_rotation_y(-(shift / (TAU * radius)).atan());
    let p = |k: usize, u: f32, out: f32| {
        let t = k as f32 / N as f32;
        let a = TAU * t;
        let r = radius + out;
        askew * Vec3::new(u * wide / 2.0 - shift * t, radius + 0.02 - r * a.cos(), -r * a.sin())
    };
    for k in 0..N {
        let color = if (k / 4) % 2 == 0 { srgb(0.95, 0.62, 0.08) } else { srgb(0.93, 0.92, 0.88) };
        shape.quad([p(k, -1.0, 0.0), p(k, 1.0, 0.0), p(k + 1, 1.0, 0.0), p(k + 1, -1.0, 0.0)], color);
    }
    shape
}

/// A half-pipe along z: flat in the middle, a curve up either side.
fn halfpipe(long: f32) -> Shape {
    const N: usize = 14;
    let (radius, flat) = (9.0f32, 7.0f32);
    let mut profile = Vec::new();
    for k in 0..=N {
        let a = (1.0 - k as f32 / N as f32) * 1.36;
        profile.push(Vec2::new(-flat - radius * a.sin(), radius * (1.0 - a.cos()) + 0.02));
    }
    for k in 0..=N {
        let a = k as f32 / N as f32 * 1.36;
        profile.push(Vec2::new(flat + radius * a.sin(), radius * (1.0 - a.cos()) + 0.02));
    }
    let mut shape = Shape::default();
    for (k, pair) in profile.windows(2).enumerate() {
        let color = if k == N { srgb(0.36, 0.40, 0.46) } else { srgb(0.30, 0.46, 0.62).lerp(srgb(0.75, 0.84, 0.90), pair[0].y.max(pair[1].y) / 9.0) };
        let p = |q: Vec2, z: f32| Vec3::new(q.x, q.y, z);
        shape.quad([p(pair[0], long / 2.0), p(pair[1], long / 2.0), p(pair[1], -long / 2.0), p(pair[0], -long / 2.0)], color);
    }
    shape
}

pub fn spawn(commands: &mut Commands) {
    let (orange, blue, grey) = (srgb(0.90, 0.50, 0.08), srgb(0.12, 0.28, 0.55), srgb(0.55, 0.56, 0.58));
    let colors = [Color::srgb(0.80, 0.14, 0.10), Color::srgb(0.95, 0.70, 0.12), Color::srgb(0.12, 0.36, 0.70), Color::srgb(0.16, 0.55, 0.32), Color::srgb(0.90, 0.88, 0.84)];
    let about = |y: f32| Transform::from_rotation(Quat::from_rotation_y(y));

    // Over the buses, straight ahead from the start.
    build(commands, "Kicker", ramp(9.0, 14.0, 2.6, 1.3, orange), Transform::from_xyz(0.0, 0.0, 150.0));
    for k in 0..6 {
        let color = colors[k % colors.len()];
        block(commands, Vec3::new(10.0, 2.3, 2.5), color, Transform::from_xyz(0.0, 1.25, 131.0 - 3.6 * k as f32));
        block(commands, Vec3::new(10.05, 0.7, 2.55), Color::srgb(0.08, 0.09, 0.11), Transform::from_xyz(0.0, 1.75, 131.0 - 3.6 * k as f32));
    }
    build(commands, "Landing", ramp(11.0, 20.0, 2.4, 1.0, blue), Transform::from_xyz(0.0, 0.0, 86.0) * about(PI));

    // The ski-jump on the left, crates where it lands.
    build(commands, "Ski-jump", ramp(16.0, 66.0, 13.0, 1.9, srgb(0.80, 0.84, 0.88)), Transform::from_xyz(-80.0, 0.0, 70.0));
    let crate_color = Color::srgb(0.66, 0.46, 0.25);
    for row in 0..6 {
        for k in 0..(6 - row) {
            for deep in 0..2 {
                let at = Vec3::new(-80.0 + (k as f32 - (5 - row) as f32 / 2.0) * 1.75, 0.81 + 1.61 * row as f32, -118.0 - 1.75 * deep as f32);
                loose(commands, Piece::Box { size: Vec3::splat(1.6), color: crate_color }, Collider::cuboid(1.6, 1.6, 1.6), 70.0, Transform::from_translation(at));
            }
        }
    }

    // The loop, and a wall of bricks at the end of its run.
    build(commands, "Loop", looping(), Transform::from_translation(LOOP_AT));
    for row in 0..6 {
        for k in 0..7 {
            // Not by half a brick: the last one would stand on its edge.
            let shift = if row % 2 == 0 { 0.0 } else { 0.6 };
            let at = Vec3::new(70.0 + 2.03 * k as f32 + shift, 0.51 + 1.01 * row as f32, -60.0);
            loose(commands, Piece::Box { size: Vec3::new(2.0, 1.0, 1.0), color: colors[if (row + k) % 5 == 0 { 1 } else { 0 }] }, Collider::cuboid(2.0, 1.0, 1.0), 45.0, Transform::from_translation(at));
        }
    }

    // The half-pipe, right.
    build(commands, "Half-pipe", halfpipe(150.0), Transform::from_xyz(170.0, 0.0, 40.0));

    // Bowling, straight on past the buses.
    for side in [-1.0f32, 1.0] {
        block(commands, Vec3::new(0.6, 0.5, 90.0), Color::srgb(0.75, 0.60, 0.35), Transform::from_xyz(side * 9.0, 0.25, -115.0));
    }
    loose(commands, Piece::Ball { radius: 1.7, color: Color::srgb(0.10, 0.12, 0.35) }, Collider::sphere(1.7), 420.0, Transform::from_xyz(0.0, 1.72, -84.0));
    for row in 0..4 {
        for k in 0..=row {
            let at = Vec3::new((k as f32 - row as f32 / 2.0) * 2.9, 1.66, -140.0 - 2.5 * row as f32);
            loose(commands, Piece::Pin { radius: 0.55, height: 3.3 }, Collider::cylinder(0.42, 3.3), 45.0, Transform::from_translation(at));
        }
    }

    // Dominoes round three quarters of a circle.
    for k in 0..34 {
        let a = 0.6 + 4.0 * k as f32 / 33.0;
        let at = Vec3::new(-170.0 + 32.0 * a.cos(), 2.01, -60.0 + 32.0 * a.sin());
        let color = colors[k % colors.len()];
        loose(commands, Piece::Box { size: Vec3::new(2.6, 4.0, 0.6), color }, Collider::cuboid(2.6, 4.0, 0.6), 130.0, Transform::from_translation(at) * about(-a));
    }

    // Barrels in a heap, balls big and small.
    for k in 0..30 {
        let (i, j) = (k % 6, k / 6);
        let at = Vec3::new(130.0 + 1.25 * i as f32, 0.62, -100.0 - 1.25 * j as f32);
        loose(commands, Piece::Drum { radius: 0.45, height: 1.2, color: colors[(i + j) % 4] }, Collider::cylinder(0.45, 1.2), 28.0, Transform::from_translation(at));
    }
    for k in 0..12 {
        let at = Vec3::new(-60.0 + 7.0 * (k % 4) as f32, 1.12, -190.0 - 7.0 * (k / 4) as f32);
        let ball = loose(commands, Piece::Ball { radius: 1.1, color: colors[k % 4] }, Collider::sphere(1.1), 14.0, Transform::from_translation(at));
        commands.entity(ball).insert((Restitution::new(0.75), LinearDamping(0.15), AngularDamping(0.3)));
    }
    let giant = loose(commands, Piece::Ball { radius: 4.5, color: Color::srgb(0.85, 0.12, 0.30) }, Collider::sphere(4.5), 110.0, Transform::from_xyz(35.0, 4.55, -200.0));
    commands.entity(giant).insert((Restitution::new(0.7), LinearDamping(0.2), AngularDamping(0.3)));

    // Wrecking balls over a lane on the far left.
    for k in 0..4 {
        let z = 150.0 - 22.0 * k as f32;
        let pivot = Vec3::new(-190.0, 13.0, z);
        let chain = 10.9;
        let mut frame = Shape::default();
        for side in [-1.0f32, 1.0] {
            frame.cuboid(Transform::from_xyz(side * 13.0, 6.5, 0.0), Vec3::new(0.8, 13.0, 0.8), grey);
        }
        frame.cuboid(Transform::from_xyz(0.0, 13.2, 0.0), Vec3::new(26.8, 0.8, 0.8), grey);
        commands.spawn((Drawn(frame), Transform::from_xyz(-190.0, 0.0, z)));
        for side in [-1.0f32, 1.0] {
            commands.spawn((RigidBody::Static, Collider::cuboid(0.8, 13.0, 0.8), CollisionLayers::new(Layer::Static, LayerMask::ALL), Transform::from_xyz(-190.0 + side * 13.0, 6.5, z)));
        }
        let swing = Swing { pivot, chain, phase: 0.9 * k as f32 };
        let at = Transform::from_translation(swing.at(0.0));
        let mut ball = Shape::default();
        ball.egg(Transform::default(), Vec3::splat(1.5), srgb(0.13, 0.13, 0.15));
        ball.round(Transform::from_xyz(0.0, 1.4, 0.0), 0.07, 0.07, chain - 1.4, 6, grey * 0.6);
        commands.spawn((Name::new("Wrecking ball"), swing, RigidBody::Kinematic, Collider::sphere(1.5), CollisionLayers::new(Layer::Prop, LayerMask::ALL), Drawn(ball), at));
    }

    // The turnstile.
    let mut bar = Shape::default();
    bar.round(Transform::from_xyz(0.0, -0.9, 0.0), 1.2, 1.2, 2.4, 20, blue);
    for k in 0..10 {
        let color = if k % 2 == 0 { srgb(0.95, 0.90, 0.85) } else { srgb(0.80, 0.10, 0.07) };
        for side in [-1.0f32, 1.0] {
            bar.cuboid(Transform::from_xyz(side * (2.0 + 1.6 * k as f32), 0.0, 0.0), Vec3::new(1.6, 0.8, 0.8), color);
        }
    }
    commands.spawn((
        Name::new("Turnstile"),
        RigidBody::Kinematic,
        Collider::compound(vec![(Vec3::ZERO, Quat::IDENTITY, Collider::cuboid(34.4, 0.8, 0.8)), (Vec3::ZERO, Quat::IDENTITY, Collider::cylinder(1.2, 2.0))]),
        CollisionLayers::new(Layer::Prop, LayerMask::ALL),
        AngularVelocity(Vec3::Y * 0.9),
        Drawn(bar),
        Transform::from_xyz(170.0, 0.95, -180.0),
    ));
}

fn lay_pads(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let look = PadLook::new(&mut materials);
    let mut lay = |pad: Pad, x: f32, z: f32, turn: f32, reach: f32| {
        look.lay(&mut commands, &mut meshes, pad, Transform::from_xyz(x, 0.0, z).with_rotation(Quat::from_rotation_y(turn)), reach);
    };
    // Up to speed for the buses, the ski-jump, the loop, the pins.
    lay(Pad::Push(12.0), 0.0, 180.0, 0.0, 3.0);
    for z in [170.0, 130.0, 95.0] {
        lay(Pad::Push(12.0), -80.0, z, 0.0, 3.0);
    }
    for z in [150.0, 115.0] {
        lay(Pad::Push(12.0), 84.0, z, 0.0, 3.0);
    }
    lay(Pad::Push(14.0), 0.0, -40.0, 0.0, 3.0);
    // The bouncing castle.
    for k in 0..7 {
        let a = TAU * k as f32 / 6.0;
        let (x, z) = if k == 6 { (0.0, 0.0) } else { (11.0 * a.cos(), 11.0 * a.sin()) };
        lay(Pad::Bounce(if k == 6 { 21.0 } else { 14.0 }), 120.0 + x, 200.0 + z, 0.0, 3.5);
    }
    for (x, z) in [(-30.0, 200.0), (30.0, 200.0), (-80.0, 210.0), (84.0, 0.0), (0.0, 40.0), (-130.0, 0.0), (120.0, -40.0), (-190.0, 40.0), (0.0, -180.0), (170.0, -140.0), (170.0, 140.0)] {
        lay(Pad::Charge(0.5, 6.0), x, z, FRAC_PI_2, 2.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{car::{CarInput, CarSpec, CarState, PHYSICS_HZ, car_bundle}, circuit::steer_to};

    /// A car in the yard, at speed.
    fn yard(at: Vec3, speed: f32) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, crate::SimPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / PHYSICS_HZ)));
        crate::track::spawn_ground(&mut app.world_mut().commands(), true);
        spawn(&mut app.world_mut().commands());
        let car = app.world_mut().spawn((car_bundle(CarSpec::default(), Transform::from_translation(at)), LinearVelocity(Vec3::NEG_Z * speed))).id();
        app.finish();
        app.cleanup();
        (app, car)
    }

    #[test]
    fn the_loop_can_be_driven() {
        for speed in [100.0, 130.0, 170.0] {
            let (mut app, car) = yard(LOOP_AT + Vec3::new(0.0, 0.66, 40.0), speed / 3.6);
            let (mut top, mut through) = (0.0f32, false);
            for k in 0..(6.0 * PHYSICS_HZ) as usize {
                app.update();
                let world = app.world();
                let (pos, rot) = (world.get::<Position>(car).unwrap().0, world.get::<Rotation>(car).unwrap().0);
                let speed = world.get::<CarState>(car).unwrap().speed;
                top = top.max(pos.y);
                through |= top > 15.0 && pos.y < 1.5 && pos.z < LOOP_AT.z - 20.0;
                // On the ground, straight on; in the loop, hold the wheel still.
                let steer = if pos.y < 1.0 && top < 5.0 { steer_to(&CarSpec::default(), speed, pos, rot, Vec3::new(84.0, 0.0, pos.z - 20.0)) } else { 0.0 };
                if std::env::var_os("RACING_TRACE").is_some() && k % 12 == 0 && pos.y > 0.8 {
                    let state = app.world().get::<CarState>(car).unwrap();
                    println!("{pos:.1} {speed:.0} m/s up {:.1} wheels {} wall {}", rot * Vec3::Y, state.wheels.iter().filter(|w| w.grounded).count(), state.on_wall);
                }
                *app.world_mut().get_mut::<CarInput>(car).unwrap() = CarInput { throttle: 1.0, steer, ..default() };
            }
            assert!(through, "at {speed} km/h it got {top:.1} m up");
        }
    }

    #[test]
    fn what_is_stacked_stays_up() {
        let (mut app, _) = yard(Vec3::new(200.0, 0.66, 225.0), 0.0);
        app.update();
        let find = |app: &mut App| app.world_mut().query_filtered::<(Entity, &Position, &Rotation), With<Mass>>().iter(app.world()).map(|(e, p, r)| (e, p.0, r.0)).collect::<Vec<_>>();
        let before = find(&mut app);
        for _ in 0..(5.0 * PHYSICS_HZ) as usize {
            app.update();
        }
        let after = find(&mut app);
        for (entity, a, _) in before {
            let (_, b, r) = *after.iter().find(|f| f.0 == entity).unwrap();
            assert!(a.distance(b) < 0.5 && (r * Vec3::Y).y > 0.9, "moved from {a} to {b}");
        }
    }
}
