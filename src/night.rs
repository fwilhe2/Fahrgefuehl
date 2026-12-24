//! The night anywhere but on the autobahn, which has its own: floodlights on
//! masts round the lap, light behind windows, and the others' headlights.

use std::f32::consts::PI;

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    bodywork::Livery,
    circuit::{Circuit, WIDTH},
    controls::Player,
    level::{self, Build, Level},
    playground, roadside,
    shapes::{Pane, Shape, srgb},
    sky::{Mood, look},
    stadium,
    textures::hash,
    tracks::Bed,
};

pub struct NightPlugin;

impl Plugin for NightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Build, (masts.run_if(resource_exists::<Circuit>), stadium_lights.run_if(level::at(Level::Stadium)), balloons.run_if(level::at(Level::Playground))))
            .add_systems(Update, (others, switch, glow).chain());
    }
}

/// There at night only.
#[derive(Component)]
pub struct AtNight;

/// Its material shines like that at night.
#[derive(Component)]
pub struct Glows(pub LinearRgba);

fn switch(mood: Res<Mood>, mut all: Query<&mut Visibility, With<AtNight>>) {
    let on = if *mood == Mood::Night { Visibility::Inherited } else { Visibility::Hidden };
    for mut seen in &mut all {
        seen.set_if_neq(on);
    }
}

fn glow(mood: Res<Mood>, all: Query<(&Glows, &MeshMaterial3d<StandardMaterial>)>, mut materials: ResMut<Assets<StandardMaterial>>) {
    for (Glows(color), material) in &all {
        let now = if *mood == Mood::Night { *color } else { LinearRgba::BLACK };
        if materials.get(&material.0).is_some_and(|m| m.emissive != now)
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            m.emissive = now;
        }
    }
}

/// Between two masts, m, and how high they are.
const APART: f32 = 46.0;
const HIGH: f32 = 14.0;
/// From the middle of the road to a mast.
const ASIDE: f32 = WIDTH / 2.0 + 5.0;
/// The start straight has masts by day, too; from and to, m past the line.
const STRAIGHT: (f32, f32) = (-62.0, 297.0);

/// A lamp that lights `reach` metres round what it looks at, with so many lux
/// right there.
fn flood(from: Vec3, to: Vec3, reach: f32, lux: f32) -> impl Bundle {
    let far = from.distance(to);
    let light = SpotLight {
        color: Color::srgb(0.93, 0.96, 1.0),
        intensity: lux * far * far * 4.0 * PI * look("flood", 1.0),
        range: (far * far + reach * reach).sqrt() * 1.15,
        outer_angle: (reach / far).atan().min(1.45),
        inner_angle: 0.4 * (reach / far).atan(),
        shadow_maps_enabled: false,
        ..default()
    };
    (AtNight, light, Transform::from_translation(from).looking_at(to, Vec3::X), Visibility::Hidden)
}

/// Where the masts stand round a circuit: metres past the line, and the side.
fn places(circuit: &Circuit) -> Vec<(f32, f32)> {
    let taken = roadside::taken(circuit);
    let free = |metres: f32, side: f32| {
        let at = circuit.along(metres).transform_point(Vec3::X * side * ASIDE).xz();
        let here = circuit.at_line(metres).pos;
        let elsewhere = |s: &crate::circuit::Sample| s.pos.distance(here) < 1.8 * ASIDE || s.pos.xz().distance(at) > WIDTH / 2.0 + 2.5;
        taken.iter().all(|(middle, radius)| middle.distance(at) > *radius) && circuit.samples.iter().all(elsewhere)
    };
    let count = (circuit.length / APART).round() as i32;
    let mut all = Vec::new();
    for k in 0..count {
        let metres = k as f32 * circuit.length / count as f32;
        if metres < STRAIGHT.1 || metres > circuit.length + STRAIGHT.0 {
            continue;
        }
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        // Where something else stands a little further on, or across.
        let tries = [0.0, 8.0, -8.0, 16.0, -16.0].into_iter().flat_map(|by| [(metres + by, side), (metres + by, -side)]);
        all.extend(tries.into_iter().find(|(metres, side)| free(*metres, *side)));
    }
    all
}

fn masts(mut commands: Commands, circuit: Res<Circuit>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let plain = materials.add(StandardMaterial { perceptual_roughness: 0.7, ..default() });
    let glass = materials.add(StandardMaterial { perceptual_roughness: 0.2, ..default() });
    let (steel, dark, pale) = (srgb(0.45, 0.47, 0.50), srgb(0.05, 0.06, 0.08), srgb(0.62, 0.64, 0.66));
    let (mut poles, mut lamps) = (Shape::default(), Shape::default());
    for (metres, side) in places(&circuit) {
        // x runs away from the road.
        let mut at = roadside::beside_road(&circuit, metres, side * ASIDE, 0.0);
        if side < 0.0 {
            at.rotation *= Quat::from_rotation_y(PI);
        }
        let deep = if circuit.track.bed == Bed::Land { 9.0 } else { at.translation.y } + 0.3;
        poles.round(at * Transform::from_xyz(0.0, -deep, 0.0), 0.20, 0.11, HIGH + deep, 8, steel);
        poles.cuboid(at * Transform::from_xyz(-0.8, HIGH - 0.1, 0.0), Vec3::new(1.7, 0.12, 0.12), steel);
        let road = circuit.at_line(metres).pos;
        let head = at.transform_point(Vec3::new(-1.6, HIGH, 0.0));
        for z in [-0.55, 0.55] {
            let lamp = Transform::from_translation(at.transform_point(Vec3::new(-1.6, HIGH, z))).looking_at(road, Vec3::Y);
            poles.cuboid(lamp, Vec3::new(0.95, 0.7, 0.25), dark);
            lamps.cuboid(lamp * Transform::from_xyz(0.0, 0.0, -0.14), Vec3::new(0.82, 0.56, 0.05), pale);
        }
        commands.spawn((Name::new("Flood"), flood(head, road, 42.0, 2600.0)));
    }
    // The masts of the start straight light it from farther off.
    for k in 0..8 {
        let (head, road) = (roadside::mast_head(&circuit, k), circuit.at_line(-40.0 + 45.0 * k as f32).pos);
        commands.spawn((Name::new("Flood"), flood(head, road, 48.0, 2600.0)));
    }
    commands.spawn((Name::new("Masts"), Mesh3d(meshes.add(poles.mesh())), MeshMaterial3d(plain)));
    commands.spawn((Name::new("Mast lamps"), Glows(LinearRgba::rgb(9.0, 9.2, 9.6)), Mesh3d(meshes.add(lamps.mesh())), MeshMaterial3d(glass), NotShadowCaster));
}

fn stadium_lights(mut commands: Commands) {
    for head in stadium::mast_heads() {
        // Each its own quarter, and beyond the middle.
        commands.spawn((Name::new("Flood"), flood(head, head.with_y(0.0) * 0.38, 75.0, 2300.0)));
    }
}

/// Over the playground they hang from balloons: masts would be in the way.
fn balloons(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mut shape = Shape::default();
    let reach = (playground::PAD.1 - playground::PAD.0) / 2.0;
    for x in [-0.66f32, 0.0, 0.66] {
        for z in [-0.80f32, -0.27, 0.27, 0.80] {
            let at = Vec3::new(x * reach.x, 34.0, z * reach.y);
            shape.egg(Transform::from_translation(at + Vec3::Y * 2.0), Vec3::new(2.6, 2.0, 2.6), Vec3::splat(0.9));
            commands.spawn((Name::new("Flood"), flood(at, at.with_y(0.0), 100.0, 1700.0)));
        }
    }
    let silk = materials.add(StandardMaterial { emissive: LinearRgba::rgb(4.0, 4.1, 4.3), ..default() });
    commands.spawn((Name::new("Balloons"), AtNight, Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(silk), NotShadowCaster, Visibility::Hidden));
}

/// Light behind some of the windows, as a mesh over them.
pub fn windows(panes: &[Pane], seed: u32) -> Shape {
    let mut shape = Shape::default();
    for (n, pane) in panes.iter().enumerate() {
        let r = |s: u32| hash(n as i32, seed as i32, 530 + s);
        if r(0) < 0.5 {
            shape.cuboid(pane.at, pane.size, Vec3::new(1.0, 0.62 + 0.22 * r(1), 0.26 + 0.40 * r(1) * r(1)) * (0.35 + 0.75 * r(2)));
        }
    }
    shape
}

/// Has one lamp in the middle for two: from outside one sees no difference.
#[derive(Component)]
struct Lamp;

/// The headlights of everybody else; the player's are brighter (see
/// `bodywork`).
fn others(mut commands: Commands, mood: Res<Mood>, cars: Query<(Entity, &Livery), (Without<Lamp>, Without<Player>)>) {
    if *mood != Mood::Night {
        return;
    }
    for (car, livery) in &cars {
        commands.entity(car).insert(Lamp);
        if livery.ghost {
            continue;
        }
        let light = SpotLight { color: Color::srgb(1.0, 0.96, 0.88), intensity: 40_000_000.0, range: 45.0, outer_angle: 0.30, inner_angle: 0.05, shadow_maps_enabled: false, ..default() };
        commands.entity(car).with_child((AtNight, light, Transform::from_xyz(0.0, 0.05, -2.25).looking_to(Vec3::new(0.0, -0.05, -1.0), Vec3::Y), Visibility::Hidden));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::TRACKS;

    /// Beside the road, not on it nor on another part of it, and never far to
    /// the next one.
    #[test]
    fn every_lap_is_lit() {
        for track in &TRACKS {
            let circuit = Circuit::of(track);
            let all = places(&circuit);
            for &(metres, side) in &all {
                let at = circuit.along(metres).transform_point(Vec3::X * side * ASIDE).xz();
                let near = circuit.samples.iter().map(|s| s.pos.xz().distance(at)).fold(f32::MAX, f32::min);
                assert!(near > WIDTH / 2.0 + 1.0, "{}: a mast on the road at {metres}", track.name);
            }
            for pair in all.windows(2) {
                assert!(pair[1].0 - pair[0].0 < 2.6 * APART, "{}: dark from {} to {}", track.name, pair[0].0, pair[1].0);
            }
            assert!(all[0].0 < STRAIGHT.1 + 2.0 * APART && all[all.len() - 1].0 > circuit.length + STRAIGHT.0 - 2.0 * APART, "{}", track.name);
        }
    }
}
