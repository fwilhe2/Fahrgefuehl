//! Scripted manoeuvres on flat ground, without a window: the numbers to
//! check a tuning against before (and after) driving it.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

use crate::{
    SimPlugin,
    race,
    replay::Recording,
    circuit::{self, Circuit, LapTimer},
    car::{self, CarInput, CarSpec, CarState, PHYSICS_HZ, car_bundle, gear_top_speed},
    track,
    tracks::TRACKS,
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
        let features = std::env::var_os("RACING_BENCH_TRACK").is_some();
        Self::at(spec, speed, Vec3::new(0.0, 0.66, 1500.0), features)
    }

    /// A car at `start` rolling toward −z at `speed`, settled on its springs.
    fn at(spec: &CarSpec, speed: f32, start: Vec3, features: bool) -> Self {
        Self::with(spec, speed, Transform::from_translation(start), features, None)
    }

    /// A car on the circuit's grid.
    fn on_circuit(spec: &CarSpec) -> Self {
        let circuit = Circuit::build();
        let grid = circuit.grid();
        Self::with(spec, 0.0, grid, false, Some(circuit))
    }

    fn with(spec: &CarSpec, speed: f32, start: Transform, features: bool, circuit: Option<Circuit>) -> Self {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, SimPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / PHYSICS_HZ)));
        track::spawn_ground(&mut app.world_mut().commands(), true);
        if features {
            track::spawn_features(&mut app.world_mut().commands());
        }
        if let Some(circuit) = circuit {
            circuit::spawn_circuit(&mut app.world_mut().commands(), &circuit);
            app.insert_resource(circuit);
        }
        app.world_mut().flush();
        let car = app
            .world_mut()
            .spawn((car_bundle(spec.clone(), start), LinearVelocity(start.rotation * Vec3::NEG_Z * speed), LapTimer::default()))
            .id();
        app.finish();
        app.cleanup();
        let mut sim = Self { app, car, t: 0.0, trace: false };
        // Settle on the springs, holding speed.
        for _ in 0..(0.6 * PHYSICS_HZ) as usize {
            // Hold the speed along the ground; the springs settle freely.
            let held = start.rotation * Vec3::NEG_Z * speed;
            let mut velocity = sim.app.world_mut().get_mut::<LinearVelocity>(car).unwrap();
            (velocity.0.x, velocity.0.z) = (held.x, held.z);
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

    landing(&spec);
    walls(&spec);
    laps(&spec, None);
}

/// How a car came down from a jump or a drop.
#[derive(Default)]
struct Landing {
    /// Airtime before the first touchdown, s.
    airtime: f32,
    /// Times all four wheels left the ground again after touchdown, and
    /// the longest of those hops, s.
    hops: u32,
    longest_hop: f32,
    /// Fastest the body rose after touchdown, m/s.
    rebound_speed: f32,
    /// Highest the centre of mass rose above where it settled, m.
    rebound_height: f32,
    /// Most any spring was compressed past ride height, m.
    compression: f32,
    /// Lowest corner of the chassis box above the ground, m (≤ 0: it hit).
    clearance: f32,
    /// Hardest vertical deceleration, g.
    peak_g: f32,
    /// After touchdown, until the body stops moving up and down, s.
    settle: Option<f32>,
    /// Body slip, degrees, from just before touchdown on: (time since, slip).
    slips: Vec<(f32, f32)>,
}

impl Landing {
    /// Watches the car until 3 s after its first touchdown, giving it
    /// `input` every step.
    fn watch(sim: &mut Sim, mut input: impl FnMut(&Sim) -> CarInput) -> Self {
        let mut out = Self { clearance: f32::MAX, ..default() };
        let mut flying = 0.0f32;
        let mut landed_at = None;
        let mut hop = 0.0f32;
        let mut last_vy = 0.0;
        let mut ys = Vec::new();
        let start = sim.t;
        while sim.t < start + 12.0 {
            let s = sim.step(input(sim));
            let world = sim.app.world();
            let vy = world.get::<LinearVelocity>(sim.car).unwrap().0.y;
            let rot = world.get::<Rotation>(sim.car).unwrap().0;
            let state = world.get::<CarState>(sim.car).unwrap();
            let Some(landed) = landed_at else {
                if s.airborne {
                    flying += DT;
                    out.slips = vec![(-DT, s.body_slip.abs())];
                } else if flying > 0.05 {
                    out.airtime = flying;
                    landed_at = Some(sim.t);
                    out.slips.push((0.0, s.body_slip.abs()));
                }
                last_vy = vy;
                continue;
            };
            let since = sim.t - landed;
            if since > 3.0 {
                break;
            }
            if s.airborne {
                if hop == 0.0 {
                    out.hops += 1;
                }
                hop += DT;
                out.longest_hop = out.longest_hop.max(hop);
            } else {
                hop = 0.0;
            }
            out.rebound_speed = out.rebound_speed.max(vy);
            out.peak_g = out.peak_g.max((vy - last_vy) / DT / 9.81);
            last_vy = vy;
            for w in &state.wheels {
                out.compression = out.compression.max(w.compression);
            }
            let half = car::CHASSIS / 2.0;
            for corner in [-1.0, 1.0].into_iter().flat_map(|x| [-1.0, 1.0].map(|z| Vec3::new(x * half.x, -half.y, z * half.z))) {
                out.clearance = out.clearance.min(s.position.y + (rot * corner).y);
            }
            ys.push((since, s.position.y, vy));
            out.slips.push((since, s.body_slip.abs()));
            if trace_jump() {
                let c: Vec<String> = state.wheels.iter().map(|w| if w.grounded { format!("{:+.3}", w.compression) } else { "  air ".into() }).collect();
                println!("      {:5.3}  y {:5.3}  vy {:+6.2}  pitch {:+5.1}°  {}", since, s.position.y, vy, s.pitch, c.join(" "));
            }
        }
        let rest = ys.last().map_or(0.0, |l| l.1);
        out.rebound_height = ys.iter().map(|y| y.1 - rest).fold(0.0, f32::max);
        out.settle = ys.iter().rev().find(|y| y.2.abs() > 0.1).map(|y| y.0);
        out
    }

    fn print(&self, what: &str) {
        println!("  {what:<12} air {:4.2} s   hops {} (longest {:4.2} s)   rebound {:4.2} m/s {:4.2} m   compression {:4.2} m   clearance {:+5.2} m   peak {:4.1} g   settled {}",
            self.airtime, self.hops, self.longest_hop, self.rebound_speed, self.rebound_height, self.compression,
            self.clearance, self.peak_g, self.settle.map_or("never".into(), |t| format!("{t:.2} s")));
    }
}

fn trace_jump() -> bool {
    tracing("jump")
}

/// Drops from a height and runs over the ramp: does the car land, or
/// bounce?
pub fn landing(spec: &CarSpec) {
    println!("\nlanding: from rest, and over the 12° ramp holding speed");
    for drop in [0.5, 1.0, 2.0] {
        let mut sim = Sim::at(spec, 0.0, Vec3::new(0.0, 0.66, 1500.0), false);
        let world = sim.app.world_mut();
        world.get_mut::<Position>(sim.car).unwrap().0.y += drop;
        world.get_mut::<LinearVelocity>(sim.car).unwrap().0 = Vec3::ZERO;
        world.get_mut::<AngularVelocity>(sim.car).unwrap().0 = Vec3::ZERO;
        Landing::watch(&mut sim, |_| CarInput::default()).print(&format!("drop {drop} m"));
    }
    // Coming down sideways: at 90 km/h, travelling 20° off the heading.
    {
        let v = 90.0 / 3.6;
        let mut sim = Sim::at(spec, v, Vec3::new(0.0, 0.66, 1500.0), false);
        let world = sim.app.world_mut();
        world.get_mut::<Position>(sim.car).unwrap().0.y += 1.0;
        world.get_mut::<LinearVelocity>(sim.car).unwrap().0 = Quat::from_rotation_y(20f32.to_radians()) * Vec3::NEG_Z * v;
        world.get_mut::<AngularVelocity>(sim.car).unwrap().0 = Vec3::ZERO;
        let landing = Landing::watch(&mut sim, |_| CarInput::default());
        landing.print("sideways 1 m");
        let at = |t: f32| landing.slips.iter().find(|s| s.0 >= t).map_or(0.0, |s| s.1);
        println!("  {:<12} body slip just before touchdown {:.1}°, after 0.02 s {:.1}°, 0.1 s {:.1}°, 0.3 s {:.1}°, 0.6 s {:.1}°",
            "", at(-1.0), at(0.02), at(0.1), at(0.3), at(0.6));
    }
    for speed_kmh in [60.0, 90.0, 120.0, 160.0] {
        let v = speed_kmh / 3.6;
        // Settling rolls the car 0.6 s; start so that it then has 50 m to the ramp.
        let start = Vec3::new(-110.0, 0.66, -112.0 + 50.0 + 0.6 * v);
        let mut sim = Sim::at(spec, v, start, true);
        Landing::watch(&mut sim, |sim| sim.cruise(v, 0.0)).print(&format!("ramp {speed_kmh} km/h"));
    }

    // The ten humps across the left lane, 8 to 31 cm tall.
    println!("\nhumps: the ten across the left lane, holding speed");
    for speed_kmh in [50.0, 90.0, 130.0] {
        let v = speed_kmh / 3.6;
        let start = Vec3::new(-60.0, 0.66, -60.0 + 30.0 + 0.6 * v);
        let mut sim = Sim::at(spec, v, start, true);
        let (mut air, mut hops, mut longest, mut flight) = (0.0f32, 0, 0.0f32, 0.0f32);
        let (mut compression, mut pitch, mut vy_max) = (0.0f32, 0.0f32, 0.0f32);
        let mut s = sim.snap();
        while s.position.z > -215.0 && sim.t < 20.0 {
            s = sim.step(sim.cruise(v, 0.0));
            if s.airborne {
                if flight == 0.0 {
                    hops += 1;
                }
                flight += DT;
                air += DT;
                longest = longest.max(flight);
            } else {
                flight = 0.0;
            }
            let world = sim.app.world();
            let state = world.get::<CarState>(sim.car).unwrap();
            for w in &state.wheels {
                compression = compression.max(w.compression);
            }
            pitch = pitch.max(s.pitch.abs());
            if tracing("humps") && speed_kmh == 50.0 {
                let c: Vec<String> = state.wheels.iter().map(|w| if w.grounded { format!("{:+.3}", w.compression) } else { "  air ".into() }).collect();
                println!("      z {:7.2}  y {:5.3}  vy {:+6.2}  pitch {:+5.1}°  {}", s.position.z, s.position.y, world.get::<LinearVelocity>(sim.car).unwrap().0.y, s.pitch, c.join(" "));
            }
            vy_max = vy_max.max(world.get::<LinearVelocity>(sim.car).unwrap().0.y.abs());
        }
        println!("  {:>4.0} km/h   in the air {:4.2} s in {} hops (longest {:4.2} s)   compression {:4.2} m   pitch {:4.1}°   vertical speed {:4.2} m/s   speed after {:.0} km/h",
            speed_kmh, air, hops, longest, compression, pitch, vy_max, kmh(s.state_speed));
    }
}

/// Into the runway's wall at an angle, hands off the wheel: a glance should
/// cost some speed, not spin the car or stop it.
pub fn walls(spec: &CarSpec) {
    println!("\nwall: into the runway's wall at 150 km/h, half throttle, no steering");
    for angle in [10.0f32, 20.0, 35.0] {
        let v = 150.0 / 3.6;
        let mut sim = Sim::at(spec, v, Vec3::new(-4.0, 0.66, -150.0), true);
        let turn = Quat::from_rotation_y(angle.to_radians());
        let world = sim.app.world_mut();
        let rot = world.get::<Rotation>(sim.car).unwrap().0;
        world.get_mut::<Rotation>(sim.car).unwrap().0 = turn * rot;
        world.get_mut::<LinearVelocity>(sim.car).unwrap().0 = turn * Vec3::NEG_Z * v;
        let (mut yaw, mut slip, mut spun) = (0.0f32, 0.0f32, false);
        let mut hit: Option<(f32, f32)> = None;
        let mut after = None;
        let mut s = sim.snap();
        while sim.t < 3.0 {
            s = sim.step(CarInput { throttle: 0.5, ..default() });
            let velocity = sim.app.world().get::<LinearVelocity>(sim.car).unwrap().0;
            if hit.is_none() && s.position.x < -9.5 {
                hit = Some((sim.t, velocity.length()));
            }
            if let Some((t, _)) = hit {
                yaw = yaw.max(s.yaw_rate.abs());
                slip = slip.max(s.body_slip.abs());
                spun |= s.body_slip.abs() > 90.0 || s.state_speed < 0.0;
                if after.is_none() && sim.t > t + 0.5 {
                    after = Some((velocity.length(), velocity.x));
                }
            }
        }
        let rot = sim.app.world().get::<Rotation>(sim.car).unwrap().0;
        let forward = rot * Vec3::NEG_Z;
        let heading = (-forward.x).atan2(-forward.z).to_degrees();
        let (before, (speed, away)) = (hit.map_or(0.0, |h| h.1), after.unwrap_or_default());
        println!("  {:>3.0}°   {:>3.0} → {:>3.0} km/h 0.5 s after   peak yaw {:>4.0}°/s   peak slip {:>4.1}°   moving {:+4.1} m/s off it   after 3 s: heading {:+5.1}° (+: into it), {:4.1} m from it{}",
            angle, kmh(before), kmh(speed), yaw, slip, away, heading, s.position.x + 13.7 - car::CHASSIS.x / 2.0, if spun { "   SPUN" } else { "" });
    }

    println!("\nleaning: along the wall at full throttle for 4 s, steering into it");
    for speed_kmh in [10.0, 60.0, 150.0] {
        let drive = |steer: f32| {
            let mut sim = Sim::at(spec, speed_kmh / 3.6, Vec3::new(-12.4, 0.66, -150.0), true);
            let mut hits = 0;
            let mut s = sim.snap();
            while sim.t < 4.0 {
                s = sim.step(CarInput { throttle: 1.0, steer, ..default() });
                hits = sim.app.world().get::<CarState>(sim.car).unwrap().wall_hits;
            }
            (kmh(s.state_speed), hits)
        };
        let (free, light, full) = (drive(0.0), drive(-0.25), drive(-1.0));
        println!("  from {speed_kmh:>3.0} km/h: straight {:>3.0} km/h, a quarter stick into it {:>3.0} km/h ({} hits), full stick {:>3.0} km/h ({} hits)", free.0, light.0, light.1, full.0, full.1);
    }
    for (what, metres) in [("straight", 60.0), ("sweeper", 520.0), ("banked", -250.0)] {
        for side in [-1.0f32, 1.0] {
            let circuit = Circuit::build();
            let mut start = circuit.along(metres);
            start.translation = circuit.at_line(metres).across(side * (circuit::WIDTH / 2.0 - 1.4), 0.66);
            let mut sim = Sim::with(spec, 60.0 / 3.6, start, false, Some(circuit));
            let (mut slowest, mut s) = (f32::MAX, sim.snap());
            while sim.t < 4.0 {
                s = sim.step(CarInput { throttle: 1.0, steer: side * 0.3, ..default() });
                slowest = slowest.min(s.state_speed);
            }
            let hits = sim.app.world().get::<CarState>(sim.car).unwrap().wall_hits;
            println!("  circuit, {what} {}: from 60 to {:>3.0} km/h, never below {:>3.0} ({hits} hits)", if side < 0.0 { "left " } else { "right" }, kmh(s.state_speed), kmh(slowest));
        }
    }
}

/// The bot drives three laps of the circuit: lap times to compare tunings
/// by, and a check that the circuit can be driven.
pub fn laps(spec: &CarSpec, track: Option<&str>) {
    let track = TRACKS.iter().find(|t| Some(t.key) == track).unwrap_or(&TRACKS[0]);
    println!("\n{}: the bot drives three laps from the grid", track.name);
    let circuit = Circuit::of(track);
    let grid = circuit.grid();
    let mut sim = Sim::with(spec, 0.0, grid, false, Some(circuit));
    sim.trace = false;
    let trace = tracing("lap");
    let (mut walls, mut on_wall, mut stuck, mut slow, mut slip, mut air, mut flying) = (0, false, 0, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut reported = 0;
    while sim.t < 400.0 {
        let world = sim.app.world();
        let circuit = world.resource::<Circuit>();
        let state = world.get::<CarState>(sim.car).unwrap();
        let timer = world.get::<LapTimer>(sim.car).unwrap();
        let pos = world.get::<Position>(sim.car).unwrap().0;
        let rot = world.get::<Rotation>(sim.car).unwrap().0;
        let mut input = circuit::pilot(circuit, spec, state, pos, rot, timer.at, circuit::Aim::default());
        if trace && (sim.t * 4.0).fract() < DT * 4.0 {
            let i = timer.at.unwrap_or(0);
            let off = (pos - circuit.samples[i].pos).dot(circuit.samples[i].right);
            println!("    t {:6.1}  at {:5.0} m  off {:+5.1} m  {:5.0} km/h (plan {:5.0})  steer {:+.2} t {:.2} b {:.2}  slip {:+5.1}°  yaw {:+5.1} asked {:+5.1}  y {:4.2}",
                sim.t, i as f32 * circuit::STEP, off, kmh(state.speed), kmh(circuit.plan[i]), input.steer, input.throttle, input.brake, state.body_slip.to_degrees(),
                state.yaw_rate.to_degrees(), state.yaw_target.to_degrees(), pos.y);
        }
        slow = if state.speed.abs() < 2.0 && sim.t > 3.0 { slow + DT } else { 0.0 };
        if slow > 3.0 {
            input.reset = true;
            stuck += 1;
            slow = 0.0;
        }
        let s = sim.step(input);
        let state = sim.app.world().get::<CarState>(sim.car).unwrap().clone();
        if state.on_wall && !on_wall {
            walls += 1;
            if trace || tracing("walls") {
                let at = sim.app.world().get::<LapTimer>(sim.car).unwrap().at.unwrap_or(0);
                let pos = sim.app.world().get::<Position>(sim.car).unwrap().0;
                println!("    wall at {:.0} m, {:.0} km/h, car at {:.1},{:.2},{:.1}", at as f32 * circuit::STEP, kmh(state.speed), pos.x, pos.y, pos.z);
                let car = sim.car;
                let _ = bevy::ecs::system::RunSystemOnce::run_system_once(sim.app.world_mut(), move |collisions: Collisions, names: Query<&Name>| {
                    for pair in collisions.collisions_with(car).filter(|p| p.is_touching()) {
                        let other = if pair.collider1 == car { pair.collider2 } else { pair.collider1 };
                        let normals: Vec<String> = pair.manifolds.iter().map(|m| format!("{:.2},{:.2},{:.2} pts {}", m.normal.x, m.normal.y, m.normal.z, m.points.len())).collect();
                        println!("      touching {:?}: {}", names.get(other).map(|n| n.to_string()), normals.join("; "));
                    }
                });
            }
        }
        on_wall = state.on_wall;
        slip = slip.max(s.body_slip.abs());
        flying = if s.airborne { flying + DT } else { 0.0 };
        air = air.max(flying);
        let timer = sim.app.world().get::<LapTimer>(sim.car).unwrap().clone();
        if timer.laps > reported {
            reported = timer.laps;
            let sectors: Vec<String> = timer.last_sectors.iter().map(|t| t.map_or("-".into(), |t| format!("{t:.2}"))).collect();
            println!("  lap {}  {}   sectors {}   walls touched {}   resets {}   worst slip {:.0}°   longest airtime {:.2} s",
                timer.laps, circuit::clock(timer.last.unwrap_or(0.0)), sectors.join(" / "), walls, stuck, slip, air);
            (walls, stuck, slip, air) = (0, 0, 0.0, 0.0);
            if timer.laps >= 3 {
                break;
            }
        }
    }
    if reported < 3 {
        let pos = sim.app.world().get::<Position>(sim.car).unwrap().0;
        println!("  only {reported} laps in {:.0} s; car at {:.0},{:.1},{:.0}", sim.t, pos.x, pos.y, pos.z);
    }
}

/// Drives a recording headless, on the full ground with the circuit, and
/// says what the car did: the same inputs against another tuning.
pub fn replay(spec: &CarSpec, path: &std::path::Path) {
    let recording = match Recording::load(path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("could not load {}: {e}", path.display());
            return;
        }
    };
    if (recording.hz - PHYSICS_HZ).abs() > 1e-6 {
        println!("note: recorded at {} Hz, replayed at {} Hz", recording.hz, PHYSICS_HZ);
    }
    let mut sim = Sim::with(spec, 0.0, Transform::default(), true, Some(Circuit::build()));
    {
        let world = sim.app.world_mut();
        let mut q = world.query::<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut CarState, &mut crate::damage::Damage)>();
        let (mut pos, mut rot, mut lin, mut ang, mut state, mut damage) = q.get_mut(world, sim.car).unwrap();
        recording.place(&mut pos, &mut rot, &mut lin, &mut ang, &mut state, &mut damage);
    }
    println!("replay {}: {:.1} s", path.display(), recording.steps as f64 / recording.hz);
    let (mut slip, mut top, mut walls, mut on_wall) = (0.0f32, 0.0f32, 0, false);
    let mut step = 0;
    while let Some(input) = recording.input(step) {
        let s = sim.step(input);
        step += 1;
        slip = slip.max(s.body_slip.abs());
        top = top.max(s.state_speed.abs());
        let state = sim.app.world().get::<CarState>(sim.car).unwrap();
        if state.on_wall && !on_wall {
            walls += 1;
        }
        on_wall = state.on_wall;
        if step % (PHYSICS_HZ as u32) == 0 && tracing("replay") {
            println!("    t {:5.1}  {:5.0} km/h  slip {:+5.1}°  at {:.0},{:.0}", sim.t, kmh(s.state_speed), s.body_slip, s.position.x, s.position.z);
        }
    }
    let end = sim.snap();
    let timer = sim.app.world().get::<LapTimer>(sim.car).unwrap();
    let laps = if timer.laps > 0 { format!("   laps {}, best {}", timer.laps, circuit::clock(timer.best.unwrap_or(0.0))) } else { String::new() };
    println!("  top {:.0} km/h   worst body slip {:.0}°   walls touched {}   ends at {:.0},{:.0} at {:.0} km/h{}",
        kmh(top), slip, walls, end.position.x, end.position.z, kmh(end.state_speed), laps);
}

/// Steering response: a step of the stick at speed, held, then released.
/// How fast the car answers, how far it turns for how much stick, and
/// how cleanly it lets go.
pub fn steering(spec: &CarSpec) {
    println!("\nsteering: stick stepped at t=0, held 3 s, released; speed held");
    println!("  km/h  stick   yaw °/s  lat g  radius m   63% in  90% in  overshoot   body°   straight after");
    for speed_kmh in [60.0, 100.0, 150.0, 200.0] {
        let v = speed_kmh / 3.6;
        for stick in [0.25, 0.5, 1.0] {
            let mut sim = Sim::new(spec, v);
            sim.trace = tracing(&format!("steer{speed_kmh:.0}-{stick}"));
            let mut trace = Vec::new();
            let mut body = 0.0f32;
            let mut straight = None;
            while sim.t < 6.0 {
                let steer = if sim.t < 3.0 { stick } else { 0.0 };
                let input = sim.cruise(v, steer);
                let s = sim.step(input);
                if sim.t < 3.0 {
                    trace.push((sim.t, -s.yaw_rate, s.lat_g, s.state_speed));
                    body = body.max(s.body_slip.abs());
                } else if straight.is_none() && s.yaw_rate.abs() < 1.0 && s.body_slip.abs() < 0.5 {
                    straight = Some(sim.t - 3.0);
                }
            }
            let late: Vec<_> = trace.iter().filter(|p| p.0 > 2.0).collect();
            let yaw = late.iter().map(|p| p.1).sum::<f32>() / late.len() as f32;
            let lat = late.iter().map(|p| p.2.abs()).sum::<f32>() / late.len() as f32;
            let speed = late.iter().map(|p| p.3).sum::<f32>() / late.len() as f32;
            let reach = |share: f32| trace.iter().find(|p| p.1 >= share * yaw).map(|p| p.0);
            let peak = trace.iter().map(|p| p.1).fold(0.0f32, f32::max);
            let fmt = |t: Option<f32>| t.map_or("  -  ".into(), |t| format!("{t:.2} s"));
            println!("  {:>4.0}  {:>5.2}   {:>7.1}  {:>5.2}  {:>8.0}   {}  {}   {:>6.0}%   {:>5.1}   {}",
                speed_kmh, stick, yaw, lat, speed / yaw.to_radians().max(1e-3), fmt(reach(0.63)), fmt(reach(0.9)),
                (peak / yaw - 1.0) * 100.0, body, fmt(straight));
        }
    }
}

/// Stopping: straight, and with the stick turned. How hard it slows, how
/// far it turns meanwhile, and whether it stays pointing forward.
pub fn braking(spec: &CarSpec) {
    println!("\nbraking: full brakes from t=0, stick as given");
    println!("  km/h  stick   to 60 km/h   metres   mean g   turned°   body° max");
    for speed_kmh in [120.0, 200.0] {
        for stick in [0.0, 0.5, 1.0] {
            let mut sim = Sim::new(spec, speed_kmh / 3.6);
            sim.trace = tracing(&format!("brake{speed_kmh:.0}-{stick}"));
            let (start, mut last) = (sim.snap(), sim.snap());
            let (mut turned, mut body, mut metres) = (0.0f32, 0.0f32, 0.0f32);
            while kmh(last.state_speed) > 60.0 && sim.t < 8.0 {
                let s = sim.step(CarInput { brake: 1.0, steer: stick, ..default() });
                metres += (s.position - last.position).with_y(0.0).length();
                turned -= s.yaw_rate * DT;
                body = body.max(s.body_slip.abs());
                last = s;
            }
            let g = (start.state_speed - last.state_speed) / sim.t / 9.81;
            println!("  {speed_kmh:>4.0}  {stick:>5.2}   {:>8.2} s   {metres:>6.0}   {g:>6.2}   {turned:>7.0}   {body:>6.1}", sim.t);
        }
    }
}

/// A race headless: the player's car driven by the bot at a rival's pace
/// from the back of the grid. Who wins, who touches what, and what six
/// cars cost.
pub fn race(spec: &CarSpec) {
    println!("\nrace: five rivals and the bot, three laps");
    use race::Skill::*;
    // How well the player drives (1 is the bot flat out), the rivals, the grip.
    for (pace, skill, grip) in [(0.80, Easy, 1.0), (0.86, Easy, 1.0), (0.86, Medium, 1.0), (0.92, Medium, 1.0), (0.92, Hard, 1.0), (0.98, Hard, 1.0), (0.92, Medium, 0.86)] {
        let mut sim = Sim::on_circuit(spec);
        sim.app.insert_resource(car::RoadGrip(grip));
        sim.app.world_mut().entity_mut(sim.car).insert(crate::controls::Player);
        sim.app.world_mut().resource_mut::<race::Race>().skill = skill;
        race::start(sim.app.world_mut());
        let mut last: Vec<(Entity, bool, usize)> = Vec::new();
        let (mut touches, mut walls, mut passes, mut resets) = (0, 0, 0, 0);
        let clock = std::time::Instant::now();
        let trace = tracing("race");
        while sim.t < 400.0 {
            let world = sim.app.world();
            let circuit = world.resource::<Circuit>();
            let state = world.get::<CarState>(sim.car).unwrap();
            let input = circuit::pilot(circuit, spec, state, world.get::<Position>(sim.car).unwrap().0, world.get::<Rotation>(sim.car).unwrap().0,
                world.get::<LapTimer>(sim.car).unwrap().at, circuit::Aim { pace: pace * grip.sqrt(), ..default() });
            sim.step(input);
            let world = sim.app.world_mut();
            let mut cars = world.query::<(Entity, &CarState, &Position, &race::Racer, &CarInput)>();
            let now: Vec<_> = cars.iter(world).map(|(e, s, p, r, i)| (e, s.on_wall, r.place, p.0, r.name, i.reset, s.speed)).collect();
            resets += now.iter().filter(|c| c.5).count();
            for (k, a) in now.iter().enumerate() {
                if let Some(before) = last.iter().find(|l| l.0 == a.0) {
                    if a.1 && !before.1 {
                        walls += 1;
                        if trace {
                            println!("    t {:5.1}  {} on the wall at {:.0},{:.0}, {:.0} km/h", sim.t, a.4, a.3.x, a.3.z, kmh(a.6));
                        }
                    }
                    passes += (a.2 < before.2) as i32;
                }
                touches += now[k + 1..].iter().filter(|b| b.3.distance(a.3) < 1.9).count();
            }
            last = now.iter().map(|c| (c.0, c.1, c.2)).collect();
            if now.is_empty() || world.query::<&race::Racer>().iter(world).all(|r| r.finish.is_some()) {
                break;
            }
        }
        let cost = clock.elapsed().as_secs_f32() * 1000.0 / (sim.t / DT);
        let world = sim.app.world_mut();
        let mut order: Vec<_> = world.query::<&race::Racer>().iter(world).cloned().collect();
        order.sort_by_key(|r| r.place);
        let line: Vec<String> = order.iter().map(|r| format!("{} {}", r.name, r.finish.map_or("-".into(), circuit::clock))).collect();
        println!("  player {pace:.2}, {skill:?}{}: {}", if grip < 1.0 { " in the wet" } else { "" }, line.join("   "));
        println!("    places gained {passes}, wall touches {walls}, resets {resets}, steps two cars overlapped {touches}, {cost:.2} ms a step");
    }
}

/// What the physics of a race costs, with and without the rest of the
/// ground: the same 20 s each time.
pub fn race_cost(spec: &CarSpec) {
    println!("\nsix cars for 20 s:");
    for (what, features) in [("circuit only", false), ("with the proving ground", true)] {
        let circuit = Circuit::build();
        let grid = circuit.grid();
        let mut sim = Sim::with(spec, 0.0, grid, features, Some(circuit));
        sim.app.world_mut().entity_mut(sim.car).insert(crate::controls::Player);
        race::start(sim.app.world_mut());
        while sim.t < 5.0 {
            sim.step(CarInput::default());
        }
        let clock = std::time::Instant::now();
        let mut steps = 0;
        while sim.t < 25.0 {
            sim.step(CarInput { throttle: 0.5, ..default() });
            steps += 1;
        }
        println!("  {what:<26} {:.2} ms a step", clock.elapsed().as_secs_f32() * 1000.0 / steps as f32);
    }
}
