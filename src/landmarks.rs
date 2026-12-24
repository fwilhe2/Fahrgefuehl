//! Things to know the way by: bridges over the circuit, a village with a
//! church behind the sweeper, wind turbines on the hills.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    circuit::{Circuit, WIDTH},
    level::Build,
    night::{self, AtNight},
    scenery::Flats,
    shapes::{Shape, srgb},
    textures::hash,
    tracks::TRACKS,
};

/// The village's middle, x and z, and how far it reaches, m.
pub const VILLAGE: (Vec2, f32) = (Vec2::new(590.0, -1010.0), 105.0);
const TURBINES: &[(f32, f32)] = &[(-520.0, -1750.0), (-250.0, -1880.0), (60.0, -1960.0), (1650.0, -1250.0), (1790.0, -960.0), (1850.0, -650.0), (-900.0, -500.0), (-980.0, -180.0)];

pub struct LandmarksPlugin;

impl Plugin for LandmarksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Build, build.run_if(resource_exists::<Circuit>)).add_systems(Update, spin);
    }
}

/// A turbine's rotor and how fast it turns, rad/s.
#[derive(Component)]
pub struct Rotor(pub f32);

fn spin(time: Res<Time>, mut rotors: Query<(&Rotor, &mut Transform)>) {
    for (Rotor(rate), mut transform) in &mut rotors {
        transform.rotate_local_z(rate * time.delta_secs());
    }
}

/// A house: walls, a gabled roof along x, windows.
pub fn house(shape: &mut Shape, at: Transform, size: Vec3, seed: u32) {
    let r = |k: i32| hash(k, 3, seed);
    let wall = srgb(0.93, 0.90, 0.83).lerp([srgb(0.88, 0.74, 0.55), srgb(0.82, 0.84, 0.84), srgb(0.90, 0.82, 0.66)][(r(0) * 2.99) as usize], r(1));
    let roof = srgb(0.52, 0.21, 0.14).lerp(srgb(0.36, 0.22, 0.18), r(2));
    house_of(shape, at, size, wall, roof);
}

/// The same with a wall and a roof of these colours.
pub fn house_of(shape: &mut Shape, at: Transform, size: Vec3, wall: Vec3, roof: Vec3) {
    let (w, h, d) = (size.x, size.y, size.z);
    shape.cuboid(at * Transform::from_xyz(0.0, h / 2.0 - 1.0, 0.0), Vec3::new(w, h + 2.0, d), wall);
    let top = h + d * 0.42;
    let p = |x: f32, y: f32, z: f32| at.transform_point(Vec3::new(x, y, z));
    let (e, o) = (w / 2.0 + 0.4, d / 2.0 + 0.5);
    let eave = h - 0.35;
    shape.quad([p(-e, eave, o), p(e, eave, o), p(e, top, 0.0), p(-e, top, 0.0)], roof);
    shape.quad([p(e, eave, -o), p(-e, eave, -o), p(-e, top, 0.0), p(e, top, 0.0)], roof);
    // The gables, a quad folded to a triangle.
    let g = w / 2.0;
    shape.quad([p(g, h, d / 2.0), p(g, h, -d / 2.0), p(g, top - 0.2, 0.0), p(g, top - 0.2, 0.0)], wall);
    shape.quad([p(-g, h, -d / 2.0), p(-g, h, d / 2.0), p(-g, top - 0.2, 0.0), p(-g, top - 0.2, 0.0)], wall);
    shape.cuboid(at * Transform::from_xyz(w * 0.22, top - 0.1, d * 0.12), Vec3::new(0.7, 1.7, 0.7), roof * 0.7);
    let glass = srgb(0.16, 0.19, 0.24);
    let floors = (h / 2.7).round().max(1.0) as i32;
    for floor in 0..floors {
        let y = 1.5 + 2.7 * floor as f32;
        let n = (w / 2.6) as i32;
        for k in 0..n {
            let x = (k as f32 + 0.5) / n as f32 * w - w / 2.0;
            for side in [-1.0f32, 1.0] {
                let window = at * Transform::from_xyz(x, y, side * d / 2.0);
                shape.cuboid(window, Vec3::new(1.0, 1.25, 0.08), glass);
                shape.pane(window, Vec3::new(1.0, 1.25, 0.08));
            }
        }
    }
}

pub fn church(shape: &mut Shape, at: Transform) {
    house(shape, at * Transform::from_xyz(9.0, 0.0, 0.0), Vec3::new(18.0, 7.5, 9.0), 4);
    let (stone, slate) = (srgb(0.90, 0.88, 0.82), srgb(0.20, 0.27, 0.27));
    shape.cuboid(at * Transform::from_xyz(-2.5, 9.0, 0.0), Vec3::new(5.4, 20.0, 5.4), stone);
    shape.round(at * Transform::from_xyz(-2.5, 19.0, 0.0).with_rotation(Quat::from_rotation_y(PI / 8.0)), 3.6, 0.05, 15.0, 8, slate);
    for turn in 0..4 {
        let face = at * Transform::from_xyz(-2.5, 0.0, 0.0) * Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2 * turn as f32));
        shape.cuboid(face * Transform::from_xyz(0.0, 15.8, 2.7), Vec3::new(1.9, 1.9, 0.12), srgb(0.10, 0.12, 0.16));
        shape.cuboid(face * Transform::from_xyz(0.0, 16.1, 2.78), Vec3::new(0.12, 0.8, 0.05), srgb(0.95, 0.80, 0.30));
        shape.cuboid(face * Transform::from_xyz(0.25, 15.8, 2.78), Vec3::new(0.6, 0.12, 0.05), srgb(0.95, 0.80, 0.30));
        shape.cuboid(face * Transform::from_xyz(0.0, 12.0, 2.7), Vec3::new(1.2, 2.4, 0.1), srgb(0.12, 0.14, 0.18));
    }
}

const SHELL: Vec3 = Vec3::new(0.85, 0.87, 0.89);

/// Where a turbine's rotor is, from its foot.
pub fn hub(turn: Quat) -> Vec3 {
    Vec3::Y * 74.6 + turn * Vec3::Z * 5.0
}

pub fn tower(shape: &mut Shape, foot: Vec3, turn: Quat) {
    shape.round(Transform::from_translation(foot), 2.1, 1.1, 74.0, 14, SHELL);
    shape.cuboid(Transform::from_translation(foot + Vec3::Y * 74.6).with_rotation(turn), Vec3::new(2.6, 2.8, 8.0), SHELL);
}

pub fn rotor() -> Shape {
    let mut rotor = Shape::default();
    rotor.egg(Transform::from_xyz(0.0, 0.0, 0.3), Vec3::new(1.3, 1.3, 1.9), SHELL);
    for k in 0..3 {
        let turn = Transform::from_rotation(Quat::from_rotation_z(TAU * k as f32 / 3.0));
        rotor.round(turn * Transform::from_rotation(Quat::from_rotation_y(0.5)).with_scale(Vec3::new(1.0, 1.0, 0.22)), 1.25, 0.25, 33.0, 8, SHELL);
    }
    rotor
}

fn build(mut commands: Commands, circuit: Res<Circuit>, flats: Res<Flats>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let home = circuit.track.key == TRACKS[0].key;
    let plain = materials.add(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.3, ..default() });
    let ground = |p: Vec2| Vec3::new(p.x, flats.height(p), p.y);

    if home {
    // The village: houses in rings round the church, turned to it more or less.
    let mut village = Shape::default();
    church(&mut village, Transform::from_translation(ground(VILLAGE.0)).with_rotation(Quat::from_rotation_y(0.4)));
    let mut seed = 0;
    for (ring, count) in [(34.0, 7), (58.0, 12), (84.0, 17)] {
        for k in 0..count {
            seed += 1;
            let r = |n: i32| hash(n, 8, seed);
            let a = TAU * (k as f32 + 0.5 * r(0)) / count as f32;
            let at = VILLAGE.0 + Vec2::from_angle(a) * (ring + 9.0 * (r(1) - 0.5));
            let size = Vec3::new(9.0 + 5.0 * r(2), if r(3) > 0.35 { 5.4 } else { 2.9 }, 7.0 + 2.0 * r(4));
            let turn = Quat::from_rotation_y(-a + FRAC_PI_2 + 0.5 * (r(5) - 0.5));
            house(&mut village, Transform::from_translation(ground(at)).with_rotation(turn), size, seed);
        }
    }
    let lit = materials.add(StandardMaterial { unlit: true, ..default() });
    commands.spawn((AtNight, Mesh3d(meshes.add(night::windows(&village.panes, 1).mesh())), MeshMaterial3d(lit), NotShadowCaster, Visibility::Hidden));
    commands.spawn((Name::new("Village"), Mesh3d(meshes.add(village.mesh())), MeshMaterial3d(plain.clone())));
    }

    // Bridges for people, with something to read.
    let (concrete, dark, white, red) = (srgb(0.70, 0.69, 0.66), srgb(0.06, 0.07, 0.09), srgb(0.92, 0.92, 0.90), srgb(0.78, 0.10, 0.07));
    let mut bridges = Shape::default();
    for &(metres, text) in circuit.track.bridges {
        let mut at = circuit.along(metres);
        // On the road's level, which is the ground's or climbs with it.
        at.translation.y -= 0.66;
        if at.translation.y < 0.3 {
            at.translation.y = 0.0;
        }
        let put = |x: f32, y: f32, z: f32| at * Transform::from_xyz(x, y, z);
        let reach = WIDTH / 2.0 + 3.2;
        bridges.cuboid(put(0.0, 6.3, 0.0), Vec3::new(2.0 * reach + 4.0, 0.45, 3.4), concrete);
        for side in [-1.0f32, 1.0] {
            bridges.cuboid(put(side * reach, 3.1, 0.0), Vec3::new(1.0, 6.4, 2.6), concrete * 0.9);
            // Ramps of steps down to the grass.
            for step in 0..14 {
                let f = step as f32 / 14.0;
                bridges.cuboid(put(side * (reach + 2.2 + 8.0 * f), 6.2 * (1.0 - f) - 0.1, 0.0), Vec3::new(0.62, 0.35, 2.8), concrete * 0.8);
            }
            let front = put(0.0, 7.05, side * 1.7);
            bridges.cuboid(front, Vec3::new(2.0 * reach + 3.0, 1.25, 0.12), dark);
            bridges.cuboid(front * Transform::from_xyz(0.0, -0.72, 0.0), Vec3::new(2.0 * reach + 3.0, 0.16, 0.16), red);
            let face = front * Transform::from_rotation(Quat::from_rotation_y(if side > 0.0 { 0.0 } else { PI })) * Transform::from_xyz(0.0, 0.05, 0.07);
            bridges.text(face, text, 0.85, white);
        }
    }
    commands.spawn((Name::new("Bridges"), Mesh3d(meshes.add(bridges.mesh())), MeshMaterial3d(plain.clone())));

    // Turbines.
    let mut towers = Shape::default();
    let rotor = meshes.add(rotor().mesh());
    // On the hills round about, elsewhere.
    let (low, high) = circuit.bounds();
    let (middle, reach) = ((low + high) / 2.0, (high - low) / 2.0 + 620.0);
    let elsewhere: Vec<(f32, f32)> = (0..7).map(|k| (middle + Vec2::from_angle(0.62 * k as f32 + 2.6) * reach).into()).collect();
    for (k, &(x, z)) in if home { TURBINES } else { &elsewhere[..] }.iter().enumerate() {
        let foot = ground(Vec2::new(x, z)) - Vec3::Y * 2.0;
        let turn = Quat::from_rotation_y(0.5 + 0.2 * hash(k as i32, 0, 12));
        tower(&mut towers, foot, turn);
        commands.spawn((
            Name::new("Rotor"),
            Rotor(0.75 + 0.3 * hash(k as i32, 1, 12)),
            Mesh3d(rotor.clone()),
            MeshMaterial3d(plain.clone()),
            Transform::from_translation(foot + hub(turn)).with_rotation(turn * Quat::from_rotation_z(k as f32)),
        ));
    }
    commands.spawn((Name::new("Towers"), Mesh3d(meshes.add(towers.mesh())), MeshMaterial3d(plain)));
}
