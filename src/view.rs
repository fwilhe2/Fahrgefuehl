//! What the player sees: the car's body and wheels, the chase camera, the
//! light, and debug gizmos.

use std::f32::consts::FRAC_PI_2;

use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    light::CascadeShadowConfigBuilder,
    prelude::*,
    transform::TransformSystems,
};

use crate::{
    car::{CHASSIS, CarSpec, CarState},
    controls::Player,
};

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.55, 0.7, 0.88)))
            .insert_resource(GlobalAmbientLight { color: Color::WHITE, brightness: 600.0, ..default() })
            .init_resource::<ViewSettings>()
            .add_systems(Startup, setup)
            .add_systems(Update, (dress_cars, toggles, gizmos))
            .add_systems(PostUpdate, (place_wheels, chase).before(TransformSystems::Propagate));
    }
}

#[derive(Resource)]
pub struct ViewSettings {
    pub gizmos: bool,
    pub camera: CameraMode,
    pub fov_slow: f32,
    pub fov_fast: f32,
    pub distance: f32,
    pub height: f32,
    /// How fast the camera swings round behind the car, 1/s.
    pub swing: f32,
    /// How much the camera looks along the direction of travel instead of the heading.
    pub drift_look: f32,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            gizmos: std::env::var_os("RACING_GIZMOS").is_some(),
            camera: CameraMode::Chase,
            fov_slow: 62.0,
            fov_fast: 82.0,
            distance: 6.2,
            height: 2.0,
            swing: 5.0,
            drift_look: 0.4,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CameraMode {
    Chase,
    Far,
    Hood,
}

#[derive(Component, Default)]
struct Chase {
    yaw: f32,
    speed: f32,
    ready: bool,
}

#[derive(Component)]
struct WheelLook(usize);

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: 62f32.to_radians(), near: 0.1, far: 5000.0, ..default() }),
        Tonemapping::TonyMcMapface,
        Transform::from_xyz(0.0, 3.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
        Chase::default(),
    ));
    commands.spawn((
        DirectionalLight { illuminance: 12_000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, 0.7, -0.85, 0.0)),
        CascadeShadowConfigBuilder { maximum_distance: 150.0, first_cascade_far_bound: 15.0, ..default() }.build(),
    ));
}

fn dress_cars(
    mut commands: Commands,
    cars: Query<(Entity, &CarSpec), Added<CarState>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, spec) in &cars {
        let paint = materials.add(StandardMaterial {
            base_color: Color::srgb(0.78, 0.06, 0.05),
            perceptual_roughness: 0.25,
            metallic: 0.3,
            ..default()
        });
        let glass = materials.add(StandardMaterial { base_color: Color::srgb(0.05, 0.06, 0.08), perceptual_roughness: 0.1, ..default() });
        let light = materials.add(StandardMaterial { base_color: Color::WHITE, emissive: LinearRgba::rgb(4.0, 4.0, 3.5), ..default() });
        let tail = materials.add(StandardMaterial { base_color: Color::srgb(0.5, 0.0, 0.0), emissive: LinearRgba::rgb(2.0, 0.0, 0.0), ..default() });
        let tyre = materials.add(StandardMaterial { base_color: Color::srgb(0.04, 0.04, 0.04), perceptual_roughness: 0.9, ..default() });
        let rim = materials.add(StandardMaterial { base_color: Color::srgb(0.7, 0.7, 0.72), metallic: 0.8, perceptual_roughness: 0.3, ..default() });

        let half = CHASSIS / 2.0;
        commands.entity(entity).insert(Visibility::default()).with_children(|car| {
            // Slimmer and higher than the collider, so the wheels show.
            car.spawn((Mesh3d(meshes.add(Cuboid::new(spec.track_width - 0.06, 0.44, CHASSIS.z))), MeshMaterial3d(paint.clone()), Transform::from_xyz(0.0, 0.06, 0.0)));
            car.spawn((
                Mesh3d(meshes.add(Cuboid::new(1.6, 0.45, 2.1))),
                MeshMaterial3d(glass),
                Transform::from_xyz(0.0, half.y + 0.2, 0.35),
            ));
            car.spawn((
                Mesh3d(meshes.add(Cuboid::new(1.5, 0.06, 1.7))),
                MeshMaterial3d(paint),
                Transform::from_xyz(0.0, half.y + 0.44, 0.45),
            ));
            for x in [-0.65, 0.65] {
                car.spawn((Mesh3d(meshes.add(Cuboid::new(0.35, 0.12, 0.05))), MeshMaterial3d(light.clone()), Transform::from_xyz(x, 0.1, -half.z)));
                car.spawn((Mesh3d(meshes.add(Cuboid::new(0.4, 0.1, 0.05))), MeshMaterial3d(tail.clone()), Transform::from_xyz(x, 0.12, half.z)));
            }
            let radius = spec.wheel_radius;
            for i in 0..4 {
                car.spawn((WheelLook(i), Transform::from_translation(spec.mount(i)), Visibility::default()))
                    .with_children(|wheel| {
                        wheel.spawn((
                            Mesh3d(meshes.add(Cylinder::new(radius, 0.26))),
                            MeshMaterial3d(tyre.clone()),
                            Transform::from_rotation(Quat::from_rotation_z(FRAC_PI_2)),
                        ));
                        // A spoke, so the wheel is seen to turn.
                        wheel.spawn((
                            Mesh3d(meshes.add(Cuboid::new(0.27, radius * 1.4, 0.09))),
                            MeshMaterial3d(rim.clone()),
                            Transform::default(),
                        ));
                    });
            }
        });
    }
}

fn place_wheels(cars: Query<(&CarSpec, &CarState, &Children)>, mut wheels: Query<(&WheelLook, &mut Transform)>) {
    for (spec, state, children) in &cars {
        for child in children.iter() {
            let Ok((look, mut transform)) = wheels.get_mut(child) else { continue };
            let wheel = &state.wheels[look.0];
            transform.translation = spec.mount(look.0) + Vec3::Y * wheel.compression;
            transform.rotation = Quat::from_rotation_y(-wheel.steer) * Quat::from_rotation_x(-wheel.spin);
        }
    }
}

fn toggles(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<ViewSettings>) {
    if keys.just_pressed(KeyCode::KeyG) {
        settings.gizmos = !settings.gizmos;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        settings.camera = match settings.camera {
            CameraMode::Chase => CameraMode::Far,
            CameraMode::Far => CameraMode::Hood,
            CameraMode::Hood => CameraMode::Chase,
        };
    }
}

fn chase(
    time: Res<Time>,
    settings: Res<ViewSettings>,
    car: Single<(&Transform, &CarState), With<Player>>,
    camera: Single<(&mut Transform, &mut Projection, &mut Chase), Without<Player>>,
) {
    let dt = time.delta_secs();
    let (car_tf, state) = *car;
    let (mut cam_tf, mut projection, mut chase) = camera.into_inner();

    let forward = car_tf.rotation * Vec3::NEG_Z;
    let heading = (-forward.x).atan2(-forward.z);
    // Look partly along the direction of travel, so a drift shows the car
    // sideways in the frame instead of swinging the world round.
    let target = heading - state.body_slip * settings.drift_look;
    if !chase.ready {
        chase.yaw = heading;
        chase.ready = true;
    }
    let mut delta = (target - chase.yaw) % std::f32::consts::TAU;
    if delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    } else if delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    chase.yaw += delta * (1.0 - (-settings.swing * dt).exp());
    // Distance grows with speed, a little behind it, so acceleration pulls away from the camera.
    chase.speed += (state.speed.abs() - chase.speed) * (1.0 - (-2.0 * dt).exp());

    let dir = Vec3::new(-chase.yaw.sin(), 0.0, -chase.yaw.cos());
    let fast = (chase.speed / 75.0).clamp(0.0, 1.0);
    let fov = settings.fov_slow + (settings.fov_fast - settings.fov_slow) * fast * fast.sqrt();
    let car_pos = car_tf.translation;
    match settings.camera {
        CameraMode::Chase | CameraMode::Far => {
            let far = if settings.camera == CameraMode::Far { 1.6 } else { 1.0 };
            let distance = (settings.distance + chase.speed * 0.012) * far;
            let eye = car_pos - dir * distance + Vec3::Y * settings.height * far;
            cam_tf.translation = eye;
            cam_tf.look_at(car_pos + Vec3::Y * 0.8 + dir * 2.5, Vec3::Y);
        }
        CameraMode::Hood => {
            cam_tf.translation = car_tf.transform_point(Vec3::new(0.0, 0.75, -0.6));
            cam_tf.rotation = car_tf.rotation;
        }
    }
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = fov.to_radians();
    }
}

fn gizmos(settings: Res<ViewSettings>, cars: Query<(&GlobalTransform, &CarSpec, &CarState)>, mut gizmos: Gizmos) {
    if !settings.gizmos {
        return;
    }
    for (tf, spec, state) in &cars {
        let com = tf.transform_point(spec.center_of_mass());
        gizmos.sphere(Isometry3d::from_translation(com), 0.12, Color::srgb(1.0, 1.0, 0.0));
        for (i, wheel) in state.wheels.iter().enumerate() {
            let strut = tf.transform_point(spec.mount(i) + Vec3::Y * (spec.bump_travel + 0.2));
            if !wheel.grounded {
                gizmos.line(strut, tf.transform_point(spec.mount(i) - Vec3::Y * (spec.droop_travel + spec.wheel_radius)), Color::srgb(1.0, 0.2, 0.2));
                continue;
            }
            let contact = tf.transform_point(wheel.contact);
            gizmos.line(strut, contact, Color::srgb(0.2, 1.0, 0.3));
            // Force per wheel, 1 m per 5 kN, green to red as it nears the limit.
            let force = tf.affine().transform_vector3(wheel.force) / 5000.0;
            let t = wheel.usage.clamp(0.0, 1.2) / 1.2;
            let color = Color::srgb(t * 2.0, 2.0 - 2.0 * t, 0.1);
            gizmos.arrow(contact, contact + force, color);
            let load = tf.affine().transform_vector3(Vec3::Y) * wheel.load / 10000.0;
            gizmos.line(contact, contact + load, Color::srgb(0.3, 0.5, 1.0));
        }
    }
}
