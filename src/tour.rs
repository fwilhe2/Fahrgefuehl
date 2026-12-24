//! `RACING_TOUR=dir cargo run`: parks the car at a few fixed places, takes
//! the same screenshots every time and prints what each view costs the
//! GPU, to compare one look against another.

use avian3d::prelude::*;
use bevy::{
    diagnostic::DiagnosticsStore,
    prelude::*,
    render::{
        diagnostic::RenderDiagnosticsPlugin,
        view::screenshot::{Screenshot, save_to_disk},
    },
    transform::TransformSystems,
};

use crate::{car::CarState, circuit::Circuit, controls::Player};

struct Stop {
    name: &'static str,
    /// Metres past the start line, or a place on the proving ground.
    at: Place,
    /// Where the camera is and looks, in the car's frame.
    eye: Vec3,
    look: Vec3,
}

#[derive(Clone, Copy)]
enum Place {
    Lap(f32),
    Proving(f32, f32),
}

const CHASE: (Vec3, Vec3) = (Vec3::new(0.0, 2.0, 6.4), Vec3::new(0.0, 0.8, -2.5));

const STOPS: &[Stop] = &[
    Stop { name: "1-grid", at: Place::Lap(-25.0), eye: CHASE.0, look: CHASE.1 },
    Stop { name: "2-front", at: Place::Lap(-25.0), eye: Vec3::new(-3.0, 1.1, -4.6), look: Vec3::new(0.2, 0.2, 0.0) },
    Stop { name: "3-rear", at: Place::Lap(-25.0), eye: Vec3::new(3.2, 1.3, 4.4), look: Vec3::new(0.0, 0.2, 0.0) },
    Stop { name: "4-sweeper", at: Place::Lap(560.0), eye: CHASE.0, look: CHASE.1 },
    Stop { name: "5-chicane", at: Place::Lap(850.0), eye: CHASE.0, look: CHASE.1 },
    Stop { name: "6-hairpin", at: Place::Lap(1160.0), eye: CHASE.0, look: CHASE.1 },
    Stop { name: "7-banked", at: Place::Lap(-240.0), eye: CHASE.0, look: CHASE.1 },
    Stop { name: "8-above", at: Place::Lap(700.0), eye: Vec3::new(-60.0, 45.0, 120.0), look: Vec3::new(30.0, 0.0, -60.0) },
    Stop { name: "9-bridge", at: Place::Lap(215.0), eye: CHASE.0, look: CHASE.1 },
    Stop { name: "a-village", at: Place::Lap(560.0), eye: Vec3::new(0.0, 30.0, 0.0), look: Vec3::new(-60.0, 22.0, -60.0) },
    Stop { name: "c-trees", at: Place::Lap(850.0), eye: Vec3::new(4.0, 2.2, -8.0), look: Vec3::new(-30.0, 5.0, -50.0) },
    Stop { name: "b-proving", at: Place::Proving(0.0, 0.0), eye: CHASE.0, look: CHASE.1 },
];

/// Frames to settle at a stop, and then to time the GPU over.
const SETTLE: u32 = 40;
const TIMED: u32 = 60;

pub struct TourPlugin {
    pub dir: String,
}

#[derive(Resource)]
struct Tour {
    dir: String,
    stop: usize,
    frame: u32,
    gpu: Vec<f64>,
}

impl Plugin for TourPlugin {
    fn build(&self, app: &mut App) {
        let _ = std::fs::create_dir_all(&self.dir);
        app.add_plugins(RenderDiagnosticsPlugin)
            .insert_resource(Tour { dir: self.dir.clone(), stop: 0, frame: 0, gpu: Vec::new() })
            .add_systems(PostUpdate, tour.after(crate::view::chase).before(TransformSystems::Propagate));
    }
}

/// The GPU's milliseconds in the last frame, all passes.
fn gpu_ms(store: &DiagnosticsStore) -> f64 {
    store.iter().filter(|d| d.path().as_str().ends_with("/elapsed_gpu")).filter_map(|d| d.value()).sum()
}

fn tour(
    mut commands: Commands,
    mut tour: ResMut<Tour>,
    circuit: Res<Circuit>,
    store: Res<DiagnosticsStore>,
    car: Single<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut Transform), With<Player>>,
    camera: Single<&mut Transform, (With<Camera3d>, Without<Player>)>,
    mut exit: MessageWriter<AppExit>,
) {
    // Elsewhere than on the first circuit: ten places round the lap, and
    // two from above.
    let away: Vec<Stop> = (0..12)
        .map(|k| {
            let at = Place::Lap(circuit.length * k as f32 / 10.0 - 25.0);
            let name = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a-above", "b-above"][k];
            match k {
                10 | 11 => Stop { name, at: Place::Lap(circuit.length * (k - 10) as f32 * 0.5), eye: Vec3::new(-150.0, 160.0, 260.0), look: Vec3::new(120.0, 0.0, -120.0) },
                _ => Stop { name, at, eye: CHASE.0, look: CHASE.1 },
            }
        })
        .collect();
    let stops = if circuit.track.key == crate::tracks::TRACKS[0].key { STOPS } else { &away[..] };
    // `RACING_STOPS=2,3,9`: only those whose names start so.
    let wanted = std::env::var("RACING_STOPS").unwrap_or_default();
    let stops: Vec<&Stop> = stops.iter().filter(|s| wanted.is_empty() || wanted.split(',').any(|w| s.name.starts_with(w))).collect();
    let Some(stop) = stops.get(tour.stop) else {
        exit.write(AppExit::Success);
        return;
    };
    let (mut pos, mut rot, mut lin, mut tf) = car.into_inner();
    let place = match stop.at {
        Place::Lap(m) => circuit.along(m),
        Place::Proving(x, z) => Transform::from_xyz(x, 0.66, z),
    };
    if tour.frame == 0 {
        *tf = place;
        pos.0 = place.translation;
        rot.0 = place.rotation;
    }
    lin.0 = Vec3::new(0.0, lin.0.y, 0.0);
    let mut camera = camera.into_inner();
    *camera = Transform::from_translation(place.transform_point(stop.eye)).looking_at(place.transform_point(stop.look), Vec3::Y);

    tour.frame += 1;
    // The first stop waits for the shaders too.
    let settle = if tour.stop == 0 { 8 * SETTLE } else { SETTLE };
    if tour.frame > settle && tour.frame <= settle + TIMED {
        tour.gpu.push(gpu_ms(&store));
    }
    if tour.frame == settle + TIMED {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("{}/{}.png", tour.dir, stop.name)));
        tour.gpu.sort_by(f64::total_cmp);
        println!("{:<10} {:5.2} ms GPU", stop.name, tour.gpu[tour.gpu.len() / 2]);
        if tour.stop == 0 {
            let mut parts: Vec<(f64, String)> = store
                .iter()
                .filter(|d| d.path().as_str().ends_with("/elapsed_gpu"))
                .filter_map(|d| Some((d.average()?, d.path().as_str().trim_end_matches("/elapsed_gpu").to_string())))
                .collect();
            parts.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (ms, path) in parts.iter().take(14) {
                println!("    {ms:5.2}  {path}");
            }
        }
    }
    if tour.frame >= settle + TIMED + 10 {
        tour.stop += 1;
        tour.frame = 0;
        tour.gpu.clear();
    }
}

/// `RACING_GLIDE=300`: from that many metres past the line all cars glide
/// along the road at one speed, the camera with them, so that whatever
/// changes on them from one frame to the next is flicker. With
/// `RACING_MODE=race` and `RACING_STEP=60`.
pub struct GlidePlugin {
    pub from: f32,
}

#[derive(Resource)]
struct Glide(f32);

impl Plugin for GlidePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Glide(self.from)).add_systems(PostUpdate, glide.after(crate::view::chase).before(crate::bodywork::place_wheels).before(TransformSystems::Propagate));
    }
}

fn glide(
    time: Res<Time>,
    from: Res<Glide>,
    circuit: Res<Circuit>,
    mut physics: ResMut<Time<Physics>>,
    mut cars: Query<(&mut Transform, &mut CarState, Has<Player>), Without<Camera3d>>,
    camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    const SPEED: f32 = 45.0;
    // They stand on their wheels by then.
    let t = time.elapsed_secs() - 1.5;
    if t < 0.0 {
        return;
    }
    physics.pause();
    // The road's own samples are metres apart: smoothly from one to the next.
    let between = |metres: f32, u: f32, lift: f32| {
        let step = crate::circuit::STEP;
        let first = (metres / step).floor() * step;
        let part = (metres - first) / step;
        let (a, b) = (circuit.at_line(first), circuit.at_line(first + step));
        Transform::from_translation(a.across(u, lift).lerp(b.across(u, lift), part)).looking_to(a.forward.lerp(b.forward, part), Vec3::Y)
    };
    let mut rival = 0;
    for (mut transform, mut state, player) in &mut cars {
        let (ahead, u) = if player { (0.0, 0.0) } else { [(9.0, -2.4), (15.0, 2.2), (23.0, -1.6), (34.0, 2.0), (50.0, -2.0)][rival % 5] };
        rival += !player as usize;
        let metres = from.0 + SPEED * t + ahead;
        *transform = between(metres, u, transform.translation.y.clamp(0.3, 0.8));
        for wheel in &mut state.wheels {
            wheel.spin = SPEED * t / 0.34;
            wheel.spin_rate = SPEED / 0.34;
        }
        state.speed = SPEED;
    }
    let place = between(from.0 + SPEED * t, 0.0, 0.62);
    let (mut camera, mut lens) = camera.into_inner();
    *camera = Transform::from_translation(place.transform_point(CHASE.0)).looking_at(place.transform_point(CHASE.1), Vec3::Y);
    if let Projection::Perspective(lens) = &mut *lens {
        lens.fov = 70f32.to_radians();
    }
}

/// `RACING_KEYS="1:Enter,6:Escape,8:KeyW+3"`: presses keys at those
/// seconds, once loaded (`+3`: holds it that long), to walk through the
/// menus and the game from a script.
pub struct KeysPlugin {
    pub script: String,
}

#[derive(Resource)]
struct Script(Vec<(f32, KeyCode, f32, u8)>);

impl Plugin for KeysPlugin {
    fn build(&self, app: &mut App) {
        let steps = self.script.split(',').filter_map(|step| {
            let (at, key) = step.trim().split_once(':')?;
            let (name, hold) = key.split_once('+').unwrap_or((key, "0.05"));
            let code = match name {
                "Enter" => KeyCode::Enter,
                "Escape" => KeyCode::Escape,
                "Up" => KeyCode::ArrowUp,
                "Down" => KeyCode::ArrowDown,
                "Left" => KeyCode::ArrowLeft,
                "Right" => KeyCode::ArrowRight,
                "Space" => KeyCode::Space,
                "Shift" => KeyCode::ShiftLeft,
                "KeyW" => KeyCode::KeyW,
                "KeyA" => KeyCode::KeyA,
                "KeyS" => KeyCode::KeyS,
                "KeyD" => KeyCode::KeyD,
                "KeyR" => KeyCode::KeyR,
                "KeyT" => KeyCode::KeyT,
                "KeyC" => KeyCode::KeyC,
                "KeyQ" => KeyCode::KeyQ,
                "KeyB" => KeyCode::KeyB,
                "KeyH" => KeyCode::KeyH,
                "KeyX" => KeyCode::KeyX,
                "PageDown" => KeyCode::PageDown,
                "KeyF" => KeyCode::KeyF,
                "KeyV" => KeyCode::KeyV,
                "KeyN" => KeyCode::KeyN,
                _ => {
                    eprintln!("RACING_KEYS: no key {name}");
                    return None;
                }
            };
            Some((at.parse().ok()?, code, hold.parse().ok()?, 0))
        });
        app.insert_resource(Script(steps.collect())).add_systems(PreUpdate, press.after(bevy::input::InputSystems).before(crate::navi::pick).before(crate::controls::read_input));
    }
}

fn press(time: Res<Time<Real>>, loading: Query<(), With<crate::loading::Curtain>>, mut script: ResMut<Script>, mut keys: ResMut<ButtonInput<KeyCode>>, mut clock: Local<f32>) {
    if !loading.is_empty() {
        return;
    }
    *clock += time.delta_secs();
    for (at, key, hold, state) in &mut script.0 {
        if *state == 0 && *clock >= *at {
            keys.press(*key);
            *state = 1;
        } else if *state == 1 && *clock >= *at + *hold {
            keys.release(*key);
            *state = 2;
        }
    }
}
