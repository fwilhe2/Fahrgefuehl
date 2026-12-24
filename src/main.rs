//! A proof of concept for satisfying arcade-sim driving. See POC.md.
//!
//! `fahrgefuehl [preset.ron]` drives; `fahrgefuehl bench [preset.ron]` runs
//! scripted manoeuvres without a window and prints what the car did.

mod autobahn;
mod bench;
mod bodywork;
mod car;
mod circuit;
mod controls;
mod country;
mod damage;
mod fireworks;
mod game;
mod hand;
mod handling;
mod hud;
mod juice;
mod junction;
mod landmarks;
mod letters;
mod level;
mod loading;
mod menu;
mod navi;
mod night;
mod particles;
mod photo;
mod playground;
mod picker;
mod race;
mod replay;
mod roadside;
mod route;
mod scenery;
mod score;
mod settings;
mod shaders;
mod shapes;
mod sights;
mod skin;
mod sky;
mod slips;
mod sound;
mod stadium;
mod stunts;
mod tempomat;
mod textures;
mod tour;
mod track;
mod tracks;
mod trees;
mod tuning;
mod view;
mod weather;

use std::path::Path;

use avian3d::prelude::*;
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};

use crate::{
    car::{CarPlugin, CarSpec, PHYSICS_HZ, car_bundle},
    circuit::{CircuitPlugin, LapTimer},
    controls::{ControlsPlugin, Player},
};

/// Physics, the car model and the fixed rate: everything both the game and
/// the bench need.
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default().set(PhysicsInterpolationPlugin::interpolate_all()))
            .insert_resource(Time::<Fixed>::from_hz(PHYSICS_HZ))
            .insert_resource(SubstepCount(2))
            .add_plugins((CarPlugin, CircuitPlugin, race::RacePlugin, level::LevelPlugin, stunts::StuntsPlugin, playground::PlaygroundPlugin, stadium::StadiumPlugin, autobahn::AutobahnPlugin, damage::DamagePlugin, tempomat::TempomatPlugin));
        // The steps are many and their systems tiny: handing them round
        // between threads costs more than running them in turn.
        fn alone(app: &mut App, label: impl bevy::ecs::schedule::ScheduleLabel) {
            app.edit_schedule(label, |s| {
                s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
            });
        }
        alone(app, FixedFirst);
        alone(app, FixedPreUpdate);
        alone(app, FixedUpdate);
        alone(app, FixedPostUpdate);
        alone(app, FixedLast);
    }
}

/// The car's spec: the preset named on the command line, else
/// `presets/sports.ron` (written from the defaults if missing).
fn starting_spec(arg: Option<&str>) -> CarSpec {
    let style = std::env::var("RACING_HANDLING").ok().and_then(|k| handling::Style::named(&k)).unwrap_or_default();
    style.of(&base_spec(arg))
}

fn base_spec(arg: Option<&str>) -> CarSpec {
    let default_path = Path::new(tuning::PRESET_DIR).join("sports.ron");
    if !default_path.exists() {
        let _ = std::fs::create_dir_all(tuning::PRESET_DIR);
        let text = ron::ser::to_string_pretty(&CarSpec::default(), ron::ser::PrettyConfig::default()).unwrap();
        let _ = std::fs::write(&default_path, text);
    }
    let path = arg.map(Path::new).unwrap_or(&default_path);
    match tuning::load_preset(path) {
        Ok(spec) => spec,
        Err(e) => {
            eprintln!("could not load {}: {e}; using defaults", path.display());
            CarSpec::default()
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("bench-cost") {
        bench::cost(starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-race-cost") {
        bench::race_cost(&starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-jump") {
        bench::landing(&starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-replay") {
        let Some(path) = args.get(1) else {
            eprintln!("usage: fahrgefuehl bench-replay replays/x.ron [preset.ron]");
            return;
        };
        bench::replay(&starting_spec(args.get(2).map(String::as_str)), std::path::Path::new(path));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-lap") {
        bench::laps(&starting_spec(args.get(1).filter(|a| a.ends_with(".ron")).map(String::as_str)), args.get(1).map(String::as_str));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-steer") {
        bench::steering(&starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-brake") {
        bench::braking(&starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-race") {
        bench::race(&starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench-wall") {
        bench::walls(&starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    if args.first().map(String::as_str) == Some("bench") {
        bench::run(starting_spec(args.get(1).map(String::as_str)));
        return;
    }
    let spec = base_spec(args.first().map(String::as_str));
    // On the circuit's grid; `RACING_START=-110,-20` starts somewhere
    // else, here before the jump.
    let start = std::env::var("RACING_START")
        .ok()
        .and_then(|s| {
            let (x, z) = s.split_once(',')?;
            Some(Transform::from_xyz(x.trim().parse().ok()?, 0.8, z.trim().parse().ok()?))
        })
        .unwrap_or(Transform::from_xyz(0.0, 0.8, 0.0));

    let mut app = App::new();
    // A slow frame (the laptop's CPU throttles hard) slows the game down
    // instead of making the next frame run ever more physics steps.
    let mut clock = Time::<Virtual>::default();
    clock.set_max_delta(std::time::Duration::from_millis(50));
    app.insert_resource(clock);
    // `RACING_SIZE=1920x1080`: another window size.
    let size = std::env::var("RACING_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))))
        .unwrap_or((1280, 720));
    let mut plugins = DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window { title: "Fahrgefühl".into(), resolution: size.into(), ..default() }),
        ..default()
    });
    if !sound::wanted() {
        // Don't even open the audio device.
        plugins = plugins.disable::<bevy::audio::AudioPlugin>();
    }
    app.add_plugins(plugins)
    .add_plugins((
        SimPlugin,
        ControlsPlugin,
        view::ViewPlugin,
        bodywork::BodyworkPlugin,
        (weather::WeatherPlugin, sky::SkyPlugin),
        scenery::SceneryPlugin,
        track::TrackVisuals,
        hud::HudPlugin,
        (navi::NaviPlugin, hand::HandPlugin, picker::PickerPlugin, damage::DamageLooksPlugin),
        loading::LoadingPlugin,
        sound::SoundPlugin,
        juice::JuicePlugin,
        particles::ParticlePlugin,
        replay::ReplayPlugin,
        tuning::TuningPlugin,
    ))
    .add_plugins((handling::HandlingPlugin { base: spec.clone() }, roadside::RoadsideVisuals, game::GamePlugin, score::ScorePlugin, photo::PhotoPlugin, night::NightPlugin, fireworks::FireworksPlugin, settings::SettingsPlugin, shaders::ShadersPlugin, landmarks::LandmarksPlugin))
    .add_systems(Startup, move |mut commands: Commands| {
        commands.spawn((car_bundle(spec.clone(), start), Player, LapTimer::default()));
    })
    .add_systems(Update, circuit::switch_ground);
    if let Ok(path) = std::env::var("RACING_SCREENSHOT") {
        // In the game's own seconds, once loaded: a slow machine takes the
        // same pictures. One time or several, `3,8.5`: out.png, then out-2.png and so on.
        let after: Vec<f32> = std::env::var("RACING_SHOT_AFTER").unwrap_or("3".into()).split(',').filter_map(|s| s.trim().parse().ok()).collect();
        // A script of keys goes by the real clock, pauses included.
        let real = std::env::var_os("RACING_KEYS").is_some();
        app.add_systems(Update, move |mut commands: Commands, clock: (Res<Time<Virtual>>, Res<Time<Real>>), mut taken: Local<usize>, mut exit: MessageWriter<AppExit>| {
            let t = if real { clock.1.elapsed_secs() } else { clock.0.elapsed_secs() };
            if after.get(*taken).is_some_and(|at| t > *at) {
                *taken += 1;
                let path = if *taken == 1 { path.clone() } else { path.replace(".png", &format!("-{}.png", *taken)) };
                commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            }
            if t > after.last().unwrap_or(&3.0) + 1.5 {
                exit.write(AppExit::Success);
            }
        });
    }
    // `RACING_STEP=60`: every frame lasts a sixtieth, however long it took:
    // the same drive and the same pictures each run, one frame after the
    // other. `60,30` takes turns, as a machine at its limit does.
    let steps: Vec<f64> = std::env::var("RACING_STEP").unwrap_or_default().split(',').filter_map(|r| r.trim().parse().ok()).collect();
    if !steps.is_empty() {
        let mut frame = 0;
        app.insert_resource(bevy::time::TimeUpdateStrategy::Automatic).add_systems(Last, move |mut strategy: ResMut<bevy::time::TimeUpdateStrategy>| {
            *strategy = bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / steps[frame % steps.len()]));
            frame += 1;
        });
    }
    if let Ok(dir) = std::env::var("RACING_TOUR") {
        app.add_plugins(tour::TourPlugin { dir });
    }
    if let Some(from) = std::env::var("RACING_GLIDE").ok().and_then(|m| m.parse().ok()) {
        app.add_plugins(tour::GlidePlugin { from });
    }
    if let Ok(script) = std::env::var("RACING_KEYS") {
        app.add_plugins(tour::KeysPlugin { script });
    }
    if std::env::var_os("RACING_FPS").is_some() {
        app.add_systems(FixedFirst, |mut steps: ResMut<FixedSteps>| {
            steps.0 += 1;
            steps.2 = Some(std::time::Instant::now());
        })
        .add_systems(FixedLast, |mut steps: ResMut<FixedSteps>| {
            if let Some(start) = steps.2.take() {
                steps.1 += start.elapsed().as_secs_f32();
            }
        })
            .init_resource::<FixedSteps>()
            .add_systems(Last, frame_log);
    }
    app.run();
}

#[derive(Resource, Default)]
struct FixedSteps(u32, f32, Option<std::time::Instant>);

/// Once a second: frames, the worst frame, physics steps run.
fn frame_log(time: Res<Time<Real>>, mut steps: ResMut<FixedSteps>, mut acc: Local<(f32, u32, f32)>, cars: Query<&Transform, With<Player>>) {
    let dt = time.delta_secs();
    acc.0 += dt;
    acc.1 += 1;
    acc.2 = acc.2.max(dt);
    if acc.0 >= 1.0 {
        let pos = cars.iter().next().map(|t| t.translation).unwrap_or_default();
        // The CPU's mean clock: this laptop throttles hard.
        let mhz = std::fs::read_to_string("/proc/cpuinfo").ok().map(|text| {
            let clocks: Vec<f32> = text.lines().filter(|l| l.starts_with("cpu MHz")).filter_map(|l| l.split(':').nth(1)?.trim().parse().ok()).collect();
            clocks.iter().sum::<f32>() / clocks.len().max(1) as f32
        });
        println!("t {:5.1}  {:3} fps  worst {:5.1} ms  physics steps {:4} ({:4.0} ms)  cpu {:4.0} MHz  car at {:.0},{:.0},{:.0}",
            time.elapsed_secs(), acc.1, acc.2 * 1000.0, steps.0, steps.1 * 1000.0, mhz.unwrap_or(0.0), pos.x, pos.y, pos.z);
        *acc = (0.0, 0, 0.0);
        steps.0 = 0;
        steps.1 = 0.0;
    }
}
