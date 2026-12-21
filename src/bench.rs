//! Scripted manoeuvres on flat ground, without a window: the numbers to
//! check a tuning against before (and after) driving it.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

use crate::{
    SimPlugin,
    car::{CarInput, CarSpec, CarState, PHYSICS_HZ, car_bundle, gear_top_speed},
    track,
};

const DT: f32 = 1.0 / PHYSICS_HZ as f32;

struct Sim {
    app: App,
    car: Entity,
    t: f32,
    /// Print a line every 0.1 s.
    trace: bool,
}

/// `RACING_TRACE=liftoff` (or drift, flick) prints that manoeuvre as it runs.
fn tracing(name: &str) -> bool {
    std::env::var("RACING_TRACE").is_ok_and(|v| v == name)
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Snap {
    state_speed: f32,
    body_slip: f32,
    yaw_rate: f32,
    lat_g: f32,
    slip_front: f32,
    slip_rear: f32,
    roll: f32,
    pitch: f32,
    position: Vec3,
    gear: i32,
    airborne: bool,
}

impl Sim {
    fn new(spec: &CarSpec, speed: f32) -> Self {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, SimPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / PHYSICS_HZ)));
        track::spawn_ground(&mut app.world_mut().commands());
        if std::env::var_os("RACING_BENCH_TRACK").is_some() {
            track::spawn_features(&mut app.world_mut().commands());
        }
        app.world_mut().flush();
        let car = app
            .world_mut()
            .spawn((car_bundle(spec.clone(), Transform::from_xyz(0.0, 0.66, 1500.0)), LinearVelocity(Vec3::NEG_Z * speed)))
            .id();
        app.finish();
        app.cleanup();
        let mut sim = Self { app, car, t: 0.0, trace: false };
        // Settle on the springs, holding speed.
        for _ in 0..(0.6 * PHYSICS_HZ) as usize {
            sim.app.world_mut().get_mut::<LinearVelocity>(car).unwrap().0.z = -speed;
            sim.step(CarInput::default());
        }
        sim.t = 0.0;
        sim
    }

    fn step(&mut self, input: CarInput) -> Snap {
        *self.app.world_mut().get_mut::<CarInput>(self.car).unwrap() = input;
        self.app.update();
        self.t += DT;
        let snap = self.snap();
        if self.trace && (self.t * 10.0).fract() < DT * 10.0 {
            let state = self.app.world().get::<CarState>(self.car).unwrap();
            println!("    t {:5.2}  {:5.0} km/h  body {:6.1}°  yaw {:6.1} (asked {:6.1}) °/s  front {:6.1}° rear {:6.1}°  drift {:+.0}  in t{:.2} s{:.2}",
                self.t, snap.state_speed * 3.6, snap.body_slip, snap.yaw_rate, state.yaw_target.to_degrees(),
                snap.slip_front, snap.slip_rear, state.drift, input.throttle, input.steer);
        }
        snap
    }

    fn snap(&self) -> Snap {
        let world = self.app.world();
        let state = world.get::<CarState>(self.car).unwrap();
        let rot = world.get::<Rotation>(self.car).unwrap().0;
        let pos = world.get::<Position>(self.car).unwrap().0;
        let w = &state.wheels;
        Snap {
            state_speed: state.speed,
            body_slip: state.body_slip.to_degrees(),
            yaw_rate: state.yaw_rate.to_degrees(),
            lat_g: state.accel.y,
            slip_front: (w[0].slip_angle + w[1].slip_angle).to_degrees() / 2.0,
            slip_rear: (w[2].slip_angle + w[3].slip_angle).to_degrees() / 2.0,
            roll: (rot * Vec3::X).y.asin().to_degrees(),
            pitch: (rot * Vec3::NEG_Z).y.asin().to_degrees(),
            position: pos,
            gear: state.gear,
            airborne: w.iter().all(|w| !w.grounded),
        }
    }

    /// Throttle and brake to hold a speed, m/s.
    fn cruise(&self, target: f32, steer: f32) -> CarInput {
        let speed = self.app.world().get::<CarState>(self.car).unwrap().speed;
        let error = target - speed;
        CarInput {
            throttle: (error * 0.4 + 0.25).clamp(0.0, 1.0),
            brake: (-error * 0.3 - 0.2).clamp(0.0, 1.0),
            steer,
            ..default()
        }
    }
}

fn kmh(v: f32) -> f32 {
    v * 3.6
}

/// Drive straight down the runway with the whole track spawned, printing
/// how long physics steps take every 50 m.
pub fn cost(spec: CarSpec) {
    unsafe { std::env::set_var("RACING_BENCH_TRACK", "1") };
    let mut sim = Sim::new(&spec, 0.0);
    sim.app.world_mut().get_mut::<Position>(sim.car).unwrap().0.z = 0.0;
    let mut mark = 0.0f32;
    let mut clock = std::time::Instant::now();
    let mut steps = 0;
    while sim.t < 60.0 {
        let s = sim.step(CarInput { throttle: 0.6, ..default() });
        steps += 1;
        if -s.position.z > mark + 50.0 {
            println!("z {:6.0}  {:5.2} ms/step", s.position.z, clock.elapsed().as_secs_f32() * 1000.0 / steps as f32);
            mark = -s.position.z;
            clock = std::time::Instant::now();
            steps = 0;
        }
    }
}

pub fn run(spec: CarSpec) {
    println!("fahrgefuehl bench: flat ground, {} Hz physics", PHYSICS_HZ);
    let tops: Vec<String> = (1..=spec.gears.len() as i32).map(|g| format!("{:.0}", kmh(gear_top_speed(&spec, g)))).collect();
    println!("gear tops at redline: {} km/h\n", tops.join(" / "));

    // Launch: full throttle from rest.
    {
        let mut sim = Sim::new(&spec, 0.0);
        let (mut t100, mut t200, mut d400) = (None, None, None);
        let mut max_pitch = 0.0f32;
        let start = sim.snap().position;
        let mut last = sim.snap();
        while sim.t < 45.0 {
            let s = sim.step(CarInput { throttle: 1.0, ..default() });
            if t100.is_none() && kmh(s.state_speed) >= 100.0 {
                t100 = Some(sim.t);
            }
            if t200.is_none() && kmh(s.state_speed) >= 200.0 {
                t200 = Some(sim.t);
            }
            if d400.is_none() && (s.position - start).length() >= 400.0 {
                d400 = Some((sim.t, kmh(s.state_speed)));
            }
            max_pitch = max_pitch.max(s.pitch);
            last = s;
        }
        let fmt = |t: Option<f32>| t.map_or("-".into(), |t| format!("{t:.1} s"));
        println!("launch     0-100 {}   0-200 {}   400 m {}   top after 45 s {:.0} km/h (gear {})   squat {:.1}°",
            fmt(t100), fmt(t200), d400.map_or("-".into(), |(t, v)| format!("{t:.1} s @ {v:.0} km/h")),
            kmh(last.state_speed), last.gear, max_pitch);
    }

    // Braking from 100 km/h.
    {
        let mut sim = Sim::new(&spec, 100.0 / 3.6);
        let start = sim.snap().position;
        let mut dive = 0.0f32;
        let mut s = sim.snap();
        while s.state_speed > 0.3 && sim.t < 10.0 {
            s = sim.step(CarInput { brake: 1.0, ..default() });
            dive = dive.min(s.pitch);
        }
        let drift = (s.position.x - start.x).abs();
        println!("brake      100-0 in {:.1} m, {:.2} s   dive {:.1}°   off line {:.2} m",
            (s.position - start).length(), sim.t, dive, drift);
    }

    // Steady cornering at full lock for that speed.
    println!("\nsteady turn, full stick, speed held:");
    println!("  km/h   lat g   radius m   body°   front°   rear°   roll°");
    for speed_kmh in [40.0, 70.0, 100.0, 140.0, 180.0] {
        let v = speed_kmh / 3.6;
        let mut sim = Sim::new(&spec, v);
        let mut acc = [0.0f32; 6];
        let mut n = 0.0;
        while sim.t < 8.0 {
            let input = sim.cruise(v, 1.0);
            let s = sim.step(input);
            if sim.t > 5.0 {
                acc[0] += s.lat_g;
                acc[1] += s.state_speed / s.yaw_rate.to_radians().abs().max(1e-3);
                acc[2] += s.body_slip;
                acc[3] += s.slip_front;
                acc[4] += s.slip_rear;
                acc[5] += s.roll;
                n += 1.0;
            }
        }
        let a = acc.map(|x| x / n);
        let spun = sim.snap().state_speed.abs() < v * 0.5;
        println!("  {:>4.0}   {:>5.2}   {:>8.1}   {:>5.1}   {:>6.1}   {:>5.1}   {:>5.1}{}",
            speed_kmh, a[0], a[1], a[2], a[3], a[4], a[5], if spun { "   SPUN/SLOWED" } else { "" });
    }

    // Step steer at speed: a flick of the stick.
    println!("\nflick: full stick for 1.5 s, then centre, throttle held:");
    for speed_kmh in [80.0, 130.0, 200.0] {
        let v = speed_kmh / 3.6;
        let mut sim = Sim::new(&spec, v);
        sim.trace = tracing("flick");
        let (mut peak_slip, mut peak_roll) = (0.0f32, 0.0f32);
        let mut settle = None;
        while sim.t < 6.0 {
            let steer = if sim.t < 1.5 { 1.0 } else { 0.0 };
            let input = CarInput { throttle: 0.5, steer, ..default() };
            let s = sim.step(input);
            peak_slip = peak_slip.max(s.body_slip.abs());
            peak_roll = peak_roll.max(s.roll.abs());
            if sim.t > 1.5 && settle.is_none() && s.body_slip.abs() < 1.0 && s.yaw_rate.abs() < 2.0 {
                settle = Some(sim.t - 1.5);
            }
        }
        println!("  {:>4.0} km/h   peak body slip {:>5.1}°   peak roll {:>4.1}°   straight again after {}",
            speed_kmh, peak_slip, peak_roll, settle.map_or("never".into(), |t| format!("{t:.2} s")));
    }

    // Lift-off: cornering on throttle, then lift.
    {
        let v = 120.0 / 3.6;
        let mut sim = Sim::new(&spec, v);
        let mut peak = 0.0f32;
        sim.trace = tracing("liftoff");
        while sim.t < 6.0 {
            let input = if sim.t < 3.0 { sim.cruise(v, 0.8) } else { CarInput { steer: 0.8, ..default() } };
            let s = sim.step(input);
            if sim.t > 3.0 {
                peak = peak.max(s.body_slip.abs());
            }
        }
        println!("\nlift-off   at 120 km/h in a turn: peak body slip {:.1}° after lifting", peak);
    }

    // Handbrake drift: yank, then hold a drift with throttle and some steer,
    // then let go and see how fast it straightens.
    {
        let v = 80.0 / 3.6;
        let mut sim = Sim::new(&spec, v);
        sim.trace = tracing("drift");
        let mut slips = Vec::new();
        let mut recovered = None;
        let mut spun = false;
        while sim.t < 7.0 {
            // Yank the handbrake, then hold a little steer into the turn on
            // throttle, then let go of the stick.
            let input = if sim.t < 0.5 {
                CarInput { steer: 1.0, handbrake: 1.0, throttle: 0.3, ..default() }
            } else if sim.t < 3.5 {
                CarInput { steer: 0.3, throttle: 0.75, ..default() }
            } else {
                // Lift and centre the stick: the drift ends, the car straightens.
                CarInput { throttle: 0.0, ..default() }
            };
            let s = sim.step(input);
            spun |= s.body_slip.abs() > 90.0 || s.state_speed < 0.0;
            if (0.6..3.5).contains(&sim.t) {
                slips.push(s.body_slip.abs());
            }
            if sim.t > 3.5 && recovered.is_none() && s.body_slip.abs() < 3.0 {
                recovered = Some(sim.t - 3.5);
            }
        }
        let mean = slips.iter().sum::<f32>() / slips.len().max(1) as f32;
        let max = slips.iter().copied().fold(0.0, f32::max);
        println!("drift      handbrake at 80 km/h: body slip while held avg {:.0}° max {:.0}°, speed after {:.0} km/h, straight {} after letting go{}",
            mean, max, kmh(sim.snap().state_speed),
            recovered.map_or("never".into(), |t| format!("{t:.2} s")), if spun { "   SPUN" } else { "" });
    }

}
