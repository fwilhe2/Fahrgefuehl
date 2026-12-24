//! The car: one rigid body on four ray-cast wheels.
//!
//! Each physics step, every wheel casts a ray down from its strut. The
//! spring and damper give the wheel's load; the tyre turns the velocity of
//! its contact patch into a force no larger than friction on that load
//! allows. Weight transfer, understeer and power oversteer come out of
//! that. On top sits an arcade layer: steering that narrows with speed,
//! countersteer and yaw assists, a handbrake for drifts, extra gravity
//! and self-levelling in the air. Each of those is a number in
//! [`CarSpec`] that the tuning panel can change while driving.
//!
//! Conventions: Bevy's, so x right, y up, −z forward. Wheels are numbered
//! front left, front right, rear left, rear right.

use std::f32::consts::{PI, TAU};

use avian3d::{dynamics::rigid_body::forces::ForcesItem, prelude::*};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{damage::Damage, textures::noise};

/// Physics rate, Hz.
pub const PHYSICS_HZ: f64 = 120.0;
/// The strut's ray starts this far above full bump, m.
const RAY_HEADROOM: f32 = 0.2;
/// Bump stop stiffness, per unit corner mass (1/s²).
const BUMP_STOP: f32 = 4000.0;
/// How lossy the bump stop is, s/m: its force grows by this share per m/s
/// it is being squeezed, and fades the same way as it springs back, so it
/// soaks up a landing instead of throwing the car back up (a Hunt–Crossley
/// contact, like rubber).
const BUMP_STOP_LOSS: f32 = 3.0;
/// The bump stop lets go of the body at most this fast, m/s.
const BUMP_STOP_PART: f32 = 0.3;
/// Tyres take at most this many times their static load into account for
/// grip: a landing's spike, a step or two long, would otherwise let them
/// stop any slide dead, where a real tyre's force needs half a metre of
/// rolling to build up.
const GRIP_LOAD_MAX: f32 = 3.0;
/// On grass: the share of the grip that is left, the rolling resistance
/// on top (g), and how uneven it is, m.
const MEADOW_GRIP: f32 = 0.62;
const MEADOW_DRAG: f32 = 0.07;
const MEADOW_ROUGH: f32 = 0.030;
/// How much of the drag a full slipstream takes away.
const DRAFT_HELPS: f32 = 0.45;
/// Boost earned per second: just driving, in a full slide, in a full
/// slipstream.
const BOOST_REST: f32 = 0.012;
const BOOST_SLIDE: f32 = 0.22;
const BOOST_DRAFT: f32 = 0.09;
/// Yaw assists' gain at strength 1, 1/s: how fast a yaw rate off what the
/// stick asks for is pulled back.
const YAW_GAIN: f32 = 15.0;
/// Wall glance: a share of the speed the car hits a wall with is taken
/// off its speed along the wall, another share comes back as a bounce off
/// it (at most `WALL_BOUNCE_MAX`), and instead of the spin a corner's
/// impact gives, the nose turns to the new direction of travel in about
/// this long, s.
const WALL_SCRUB: f32 = 0.3;
const WALL_BOUNCE: f32 = 0.15;
const WALL_BOUNCE_MAX: f32 = 2.0;
const WALL_ALIGN_TIME: f32 = 0.5;
/// Leaning on a wall turns the car's nose along it, by this share of the
/// angle, rad/s per step.
const WALL_NUDGE: f32 = 0.35;
/// Below this speed slip angles are measured against it instead, m/s.
const SLIP_SPEED_FLOOR: f32 = 1.0;

#[derive(PhysicsLayer, Default, Clone, Copy, Debug)]
pub enum Layer {
    /// Ground, walls, ramps: what wheels stand on.
    #[default]
    Static,
    Car,
    /// Loose things: cones.
    Prop,
}

/// Everything that makes one car drive the way it does. A component, so
/// each car can have its own; saved and loaded as RON presets.
#[derive(Component, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CarSpec {
    // Body
    /// kg.
    pub mass: f32,
    /// Share of the weight on the front axle.
    pub weight_front: f32,
    /// Centre of mass above the chassis box's centre, m (negative: lower).
    pub com_height: f32,
    /// Multiplies the inertia of a solid box the size of the chassis.
    pub inertia_scale: f32,
    pub wheelbase: f32,
    pub track_width: f32,
    pub wheel_radius: f32,
    /// Chassis centre above the wheel hubs at ride height, m.
    pub hub_drop: f32,

    // Suspension
    /// Travel up from ride height to the bump stop, and down to full droop, m.
    pub bump_travel: f32,
    pub droop_travel: f32,
    /// Natural frequency of each axle's springs, Hz.
    pub spring_hz_front: f32,
    pub spring_hz_rear: f32,
    /// Damping ratio while the spring is compressed (bump).
    pub damping: f32,
    /// Damping ratio while it extends (rebound): higher than bump, as on a
    /// real car, so the body comes back down and stays down.
    pub rebound_damping: f32,
    /// Anti-roll bars, in units of the axle's spring rate.
    pub roll_bar_front: f32,
    pub roll_bar_rear: f32,
    /// Tyre forces act this share of the way from the contact patch up to
    /// the centre of mass: 0 is real, 1 means the car can't roll from
    /// cornering at all.
    pub roll_center: f32,

    // Tyres
    /// Friction coefficient at peak.
    pub grip: f32,
    /// Rear grip relative to front.
    pub grip_rear: f32,
    /// Slip angle at which a tyre gives most side force, degrees.
    pub peak_slip_deg: f32,
    /// Side force when sliding, as a share of the peak.
    pub slide_grip: f32,
    /// Degrees past the peak until the tyre is fully sliding.
    pub falloff_deg: f32,
    /// How much friction drops as load rises above static (0 = none).
    pub load_sensitivity: f32,
    /// How much driving or braking force eats into side grip (1 = full
    /// friction circle, 0 = independent).
    pub combined_slip: f32,
    pub rolling_resistance: f32,

    // Drivetrain
    /// Nm.
    pub peak_torque: f32,
    pub idle_rpm: f32,
    pub peak_rpm: f32,
    pub redline_rpm: f32,
    pub gears: Vec<f32>,
    pub reverse_ratio: f32,
    pub final_drive: f32,
    pub drivetrain_efficiency: f32,
    pub shift_up_rpm: f32,
    pub shift_down_rpm: f32,
    /// Torque is cut for this long on a shift, s.
    pub shift_time: f32,
    /// Share of drive to the front axle (0 = RWD, 1 = FWD).
    pub drive_front: f32,
    /// Drive force is limited to this share of the driven tyres' grip
    /// (1 = no traction control).
    pub traction_limit: f32,
    /// Engine braking when off the throttle, in g at redline.
    pub engine_brake: f32,

    // Brakes
    /// Braking capacity, g.
    pub brake_g: f32,
    /// Share of braking on the front axle.
    pub brake_bias: f32,
    /// Braking with the stick turned pulls the nose in: at full brakes and
    /// full stick the car is asked to turn this share tighter.
    pub brake_turn: f32,

    // Aero
    /// Drag force per speed², N/(m/s)².
    pub drag: f32,
    /// Downforce per speed², N/(m/s)².
    pub downforce: f32,
    pub downforce_front: f32,

    // Arcade layer
    /// Wheel angle at full lock when slow, degrees.
    pub steer_lock_deg: f32,
    /// The lock halves at this speed, m/s.
    pub steer_half_speed: f32,
    /// The lock never drops below this, degrees.
    pub steer_min_deg: f32,
    /// Front wheels turn toward the direction of travel by this share of
    /// the body's slip angle.
    pub countersteer: f32,
    /// Strength of the torque that damps yaw beyond what steering asks for.
    pub yaw_stability: f32,
    /// Strength of the torque that turns body slip past a few degrees back,
    /// outside a drift.
    pub slip_stability: f32,
    /// Seconds the steering takes from centre to full stick at 100 km/h;
    /// it scales with speed, so it is quick when slow and calm when fast.
    /// Back to centre is twice as quick.
    pub steer_time: f32,
    /// Strength of the torque that helps yaw up to what steering asks for:
    /// the car turns as much as the stick says, not more, not less.
    pub turn_in: f32,
    /// Rear side grip while the handbrake is held, as a share.
    pub handbrake_grip: f32,
    /// Time for rear grip to come back after the handbrake, s.
    pub handbrake_recovery: f32,
    /// Gravity on the car, in g.
    pub gravity_scale: f32,
    /// Strength of self-levelling in the air.
    pub air_control: f32,
    /// Drift assist: once sliding, a yaw controller holds the slip angle
    /// the stick asks for (0 = off, pure physics).
    pub drift_assist: f32,
    /// Slip angle held with the stick centred is 0.6 of this; full stick
    /// into the turn holds all of it, degrees.
    pub drift_angle_deg: f32,
    /// Slip angle on throttle that starts a drift without the handbrake, degrees.
    pub drift_entry_deg: f32,
    /// While drifting on throttle, push along the direction of travel to
    /// make up this share of what the sliding tyres scrub off.
    pub drift_keep_speed: f32,
    /// At full stick the front wheels turn this many peak slip angles past
    /// the turn's geometric angle: the slip the tyres need to push.
    pub steer_to_grip: f32,
    /// Boost: extra push, m/s², and how long a full charge lasts, s.
    pub boost_push: f32,
    pub boost_time: f32,
}

impl Default for CarSpec {
    /// A front-engined, rear-driven sports car.
    fn default() -> Self {
        Self {
            mass: 1400.0,
            weight_front: 0.52,
            com_height: -0.2,
            inertia_scale: 1.0,
            wheelbase: 2.6,
            track_width: 1.62,
            wheel_radius: 0.34,
            hub_drop: 0.3,

            bump_travel: 0.1,
            droop_travel: 0.12,
            spring_hz_front: 1.8,
            spring_hz_rear: 2.0,
            damping: 0.45,
            rebound_damping: 0.9,
            roll_bar_front: 0.5,
            roll_bar_rear: 0.25,
            roll_center: 0.45,

            grip: 1.75,
            grip_rear: 0.96,
            peak_slip_deg: 8.0,
            slide_grip: 0.78,
            falloff_deg: 14.0,
            load_sensitivity: 0.15,
            combined_slip: 0.45,
            rolling_resistance: 0.012,

            peak_torque: 460.0,
            idle_rpm: 900.0,
            peak_rpm: 5200.0,
            redline_rpm: 7600.0,
            gears: vec![3.3, 2.2, 1.66, 1.32, 1.08, 0.88],
            reverse_ratio: 3.2,
            final_drive: 3.7,
            drivetrain_efficiency: 0.88,
            shift_up_rpm: 7300.0,
            shift_down_rpm: 3600.0,
            shift_time: 0.15,
            drive_front: 0.0,
            traction_limit: 0.9,
            engine_brake: 0.08,

            brake_g: 2.6,
            brake_bias: 0.6,
            brake_turn: 0.25,

            drag: 0.6,
            downforce: 2.0,
            downforce_front: 0.45,

            steer_lock_deg: 32.0,
            steer_half_speed: 18.0,
            steer_min_deg: 4.0,
            countersteer: 0.5,
            turn_in: 0.4,
            slip_stability: 1.0,
            steer_time: 0.08,
            yaw_stability: 3.0,
            handbrake_grip: 0.35,
            handbrake_recovery: 0.6,
            gravity_scale: 1.5,
            air_control: 1.0,
            drift_assist: 0.8,
            drift_angle_deg: 32.0,
            drift_entry_deg: 10.0,
            drift_keep_speed: 0.75,
            steer_to_grip: 0.6,
            boost_push: 6.0,
            boost_time: 4.0,
        }
    }
}

/// The size of the chassis collider, m.
pub const CHASSIS: Vec3 = Vec3::new(1.86, 0.56, 4.4);

impl CarSpec {
    /// The hub of wheel `i` at ride height, in the body's frame.
    pub fn mount(&self, i: usize) -> Vec3 {
        let to_front = self.wheelbase * (1.0 - self.weight_front);
        let to_rear = self.wheelbase * self.weight_front;
        let x = if i.is_multiple_of(2) { -0.5 } else { 0.5 } * self.track_width;
        let z = if i < 2 { -to_front } else { to_rear };
        Vec3::new(x, -self.hub_drop, z)
    }

    pub fn center_of_mass(&self) -> Vec3 {
        Vec3::new(0.0, self.com_height, 0.0)
    }

    /// Principal inertia about x (pitch), y (yaw), z (roll), kg·m².
    pub fn inertia(&self) -> Vec3 {
        let [w, h, l] = CHASSIS.to_array().map(|d| d * d);
        self.mass / 12.0 * self.inertia_scale * Vec3::new(h + l, w + l, w + h)
    }

    pub fn gravity(&self) -> f32 {
        9.81 * self.gravity_scale
    }

    /// Share of the car's mass on one wheel of the axle wheel `i` sits on.
    fn corner_share(&self, i: usize) -> f32 {
        0.5 * if i < 2 { self.weight_front } else { 1.0 - self.weight_front }
    }

    /// Engine torque at full throttle, Nm.
    pub fn torque(&self, rpm: f32) -> f32 {
        let shape = if rpm < self.peak_rpm {
            let t = ((rpm - self.idle_rpm) / (self.peak_rpm - self.idle_rpm)).clamp(0.0, 1.0);
            0.6 + 0.4 * t * (2.0 - t)
        } else {
            let t = ((rpm - self.peak_rpm) / (self.redline_rpm - self.peak_rpm)).clamp(0.0, 1.0);
            1.0 - 0.22 * t * t
        };
        self.peak_torque * shape
    }

    /// Wheel angle at full lock at this forward speed, rad: what the
    /// steering rack allows, narrowing with speed.
    pub fn steer_lock(&self, speed: f32) -> f32 {
        let half = self.steer_half_speed.max(0.1);
        (self.steer_lock_deg * half / (half + speed.abs())).to_radians().max(self.steer_min_deg.to_radians())
    }

    /// The side acceleration the tyres can hold at this speed, m/s²: their
    /// grip on the car's weight and on the downforce.
    pub fn cornering(&self, speed: f32) -> f32 {
        self.grip * (self.gravity() + self.downforce * speed * speed / self.mass)
    }

    /// The yaw rate full stick asks for at this forward speed, rad/s: the
    /// tightest turn the lock allows, or the tyres can hold.
    pub fn max_yaw(&self, speed: f32) -> f32 {
        let v = speed.abs();
        let geometric = v * self.steer_lock(speed).tan() / self.wheelbase;
        geometric.min(self.cornering(speed) / v.max(1.0))
    }

    /// The stick asks for a turn, not a wheel angle: a share of
    /// [`max_yaw`](Self::max_yaw), so half stick is half the turn at any
    /// speed. Returns the wheel angle for it (rad, positive right) and the
    /// yaw rate it asks for (rad/s, positive left).
    pub fn steer_for(&self, stick: f32, speed: f32) -> (f32, f32) {
        let v = speed.abs().max(0.5);
        let yaw = stick.abs().min(1.0) * self.max_yaw(speed);
        let geometric = (self.wheelbase * yaw / v).atan();
        // The slip the front tyres need for that much side force, from the
        // curve's rising half: share = x(2 − x).
        let share = (v * yaw / self.cornering(speed)).min(1.0);
        let slip = (1.0 - (1.0 - share).sqrt()) * self.steer_to_grip * self.peak_slip_deg.to_radians();
        let wheel = (geometric + slip).min(self.steer_lock(speed).max(geometric));
        (wheel * stick.signum(), -yaw * stick.signum() * speed.signum())
    }

    /// Side force for a slip angle, as a share of what friction allows.
    pub fn lateral_curve(&self, slip: f32) -> f32 {
        let peak = self.peak_slip_deg.to_radians().max(0.001);
        let x = slip.abs() / peak;
        if x < 1.0 {
            x * (2.0 - x)
        } else {
            let t = ((slip.abs() - peak) / self.falloff_deg.to_radians().max(0.001)).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
            1.0 - (1.0 - self.slide_grip) * s
        }
    }
}

/// What a car is told to do, each axis 0..1 except steer (−1 left, +1 right).
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct CarInput {
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    pub handbrake: f32,
    /// Spend boost: above a half is on.
    pub boost: f32,
    /// Only keeping a speed: high gears, low revs.
    pub calm: bool,
    /// Put the car back on its wheels; cleared once done.
    pub reset: bool,
    /// Jump, where that is allowed (see `stunts`); cleared once done.
    pub jump: bool,
    /// Flash the headlights: let me by.
    pub flash: bool,
}

/// The road's grip against a dry one's; without it, dry.
#[derive(Resource, Clone, Copy, Debug)]
pub struct RoadGrip(pub f32);

/// Ground that is grass, all but the paved part of it (x and z from and
/// to): less grip, more drag, uneven.
#[derive(Component, Clone, Copy, Debug)]
pub struct Meadow {
    pub paved: (Vec2, Vec2),
}

impl Meadow {
    fn grows(&self, at: Vec2) -> bool {
        at.cmplt(self.paved.0).any() || at.cmpgt(self.paved.1).any()
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct WheelState {
    pub grounded: bool,
    /// On grass or earth, not on a road.
    pub soft: bool,
    /// Above ride height, m (positive: compressed).
    pub compression: f32,
    /// N.
    pub load: f32,
    /// rad.
    pub slip_angle: f32,
    pub steer: f32,
    /// How much of the available friction the tyre asked for (above 1: sliding or spinning).
    pub usage: f32,
    /// In the body's frame: the contact point and the tyre force on it.
    pub contact: Vec3,
    pub force: Vec3,
    /// For drawing: angle and rate of roll, rad and rad/s.
    pub spin: f32,
    pub spin_rate: f32,
}

impl WheelState {
    /// How hard the tyre is sliding or spinning, 0 to 1: asked for more
    /// than its grip, or turned past its peak slip angle.
    pub fn sliding(&self, spec: &CarSpec) -> f32 {
        if !self.grounded {
            return 0.0;
        }
        let over = (self.usage - 1.0) / 0.4;
        let peak = spec.peak_slip_deg.to_radians();
        let past = (self.slip_angle.abs() - 1.3 * peak) / spec.falloff_deg.to_radians().max(0.01);
        over.max(past).clamp(0.0, 1.0)
    }
}

#[derive(Component, Clone, Debug)]
pub struct CarState {
    pub wheels: [WheelState; 4],
    /// −1 reverse, 1… forward.
    pub gear: i32,
    pub rpm: f32,
    pub shift_timer: f32,
    /// Share of rear side grip left after the handbrake, recovering to 1.
    pub rear_grip: f32,
    /// m/s, along the car's heading.
    pub speed: f32,
    /// rad/s; positive turns left.
    pub yaw_rate: f32,
    pub yaw_target: f32,
    /// The stick as the steering rack has followed it so far, −1..1.
    pub steer: f32,
    /// Angle between heading and travel, rad; positive when sliding right.
    pub body_slip: f32,
    /// In g, in the body's frame: forward and rightward.
    pub accel: Vec2,
    pub airborne: f32,
    /// 0 when not drifting, else the sign of the body slip being held.
    pub drift: f32,
    drift_lift: f32,
    last_slip: f32,
    pub throttle: f32,
    pub brake: f32,
    last_velocity: Vec3,
    /// Touching a wall (anything static that isn't ground) last step.
    pub on_wall: bool,
    /// Knocks, for sound, shake and rumble: how many so far, and how hard
    /// the last was, m/s. Thumps are a spring hitting its bump stop.
    pub thumps: u32,
    pub thump: f32,
    bumped: bool,
    pub wall_hits: u32,
    pub wall_hit: f32,
    /// Which side the wall is on: 1 right, −1 left.
    pub wall_side: f32,
    /// Boost in store, 0 to 1; whether it is burning; and how much of
    /// another car's slipstream this one is in, 0 to 1 (set by `race`).
    pub boost: f32,
    pub boosting: bool,
    pub draft: f32,
    /// What damage leaves of the engine, 0 to 1, and how far a bent axle
    /// steers by itself, rad, to the right (set by `damage`).
    pub power: f32,
    pub pull: f32,
}

impl CarState {
    /// The world has turned (see `autobahn`): what it felt last turns along.
    pub fn turn(&mut self, by: Quat) {
        self.last_velocity = by * self.last_velocity;
    }
}

impl Default for CarState {
    fn default() -> Self {
        Self {
            wheels: default(),
            gear: 1,
            rpm: 900.0,
            shift_timer: 0.0,
            rear_grip: 1.0,
            speed: 0.0,
            yaw_rate: 0.0,
            yaw_target: 0.0,
            steer: 0.0,
            body_slip: 0.0,
            accel: Vec2::ZERO,
            airborne: 0.0,
            drift: 0.0,
            drift_lift: 0.0,
            last_slip: 0.0,
            throttle: 0.0,
            brake: 0.0,
            last_velocity: Vec3::ZERO,
            on_wall: false,
            thumps: 0,
            thump: 0.0,
            bumped: false,
            wall_hits: 0,
            wall_hit: 0.0,
            wall_side: 1.0,
            boost: 0.3,
            boosting: false,
            draft: 0.0,
            power: 1.0,
            pull: 0.0,
        }
    }
}

/// The physics bundle for a car; visuals are added elsewhere.
pub fn car_bundle(spec: CarSpec, pose: Transform) -> impl Bundle {
    (
        (
            Name::new("Car"),
            RigidBody::Dynamic,
            Collider::cuboid(CHASSIS.x, CHASSIS.y, CHASSIS.z),
            CollisionLayers::new(Layer::Car, [Layer::Static, Layer::Car, Layer::Prop]),
            Friction::new(0.05).with_combine_rule(CoefficientCombine::Min),
            Restitution::new(0.05).with_combine_rule(CoefficientCombine::Min),
            Mass(spec.mass),
            AngularInertia::new(spec.inertia()),
            CenterOfMass(spec.center_of_mass()),
            SleepingDisabled,
        ),
        pose,
        CarState::default(),
        CarInput::default(),
        Damage::default(),
        spec,
    )
}

pub struct CarPlugin;

impl Plugin for CarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, (reset_cars, sync_mass, drive).chain());
    }
}

/// Mass properties follow the spec when it is tuned.
fn sync_mass(mut cars: Query<(&CarSpec, &mut Mass, &mut AngularInertia, &mut CenterOfMass), Changed<CarSpec>>) {
    for (spec, mut mass, mut inertia, mut com) in &mut cars {
        mass.set_if_neq(Mass(spec.mass));
        inertia.set_if_neq(AngularInertia::new(spec.inertia()));
        com.set_if_neq(CenterOfMass(spec.center_of_mass()));
    }
}

pub fn reset_cars(
    mut cars: Query<(
        &mut CarInput,
        &mut CarState,
        &mut Position,
        &mut Rotation,
        &mut LinearVelocity,
        &mut AngularVelocity,
    )>,
) {
    for (mut input, mut state, mut pos, mut rot, mut lin, mut ang) in &mut cars {
        if !input.reset {
            continue;
        }
        input.reset = false;
        let forward = rot.0 * Vec3::NEG_Z;
        let yaw = (-forward.x).atan2(-forward.z);
        rot.0 = Quat::from_rotation_y(yaw);
        pos.0.y += 1.5;
        lin.0 = Vec3::ZERO;
        ang.0 = Vec3::ZERO;
        *state = CarState { boost: state.boost, ..default() };
    }
}

pub fn drive(
    time: Res<Time>,
    spatial: SpatialQuery,
    collisions: Collisions,
    bodies: Query<&RigidBody>,
    meadows: Query<&Meadow>,
    road: Option<Res<RoadGrip>>,
    mut cars: Query<(Entity, &CarSpec, &CarInput, &mut CarState, Forces)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let ground = SpatialQueryFilter::from_mask(Layer::Static);
    let road = road.map_or(1.0, |r| r.0);
    for (entity, spec, input, mut state, mut forces) in &mut cars {
        let state = &mut *state;
        wall_glance(entity, &collisions, &bodies, state, &mut forces);
        let pos = forces.position();
        let rot: Quat = forces.rotation();
        let inverse = rot.inverse();
        let up = rot * Vec3::Y;
        let forward = rot * Vec3::NEG_Z;
        let right = rot * Vec3::X;
        let com = pos + rot * spec.center_of_mass();
        let velocity = forces.linear_velocity();
        let g = spec.gravity();

        // Motion of the body.
        let v_forward = velocity.dot(forward);
        let v_right = velocity.dot(right);
        state.speed = v_forward;
        state.yaw_rate = forces.angular_velocity().dot(up);
        let slip_fade = ((v_forward.abs() - 2.0) / 4.0).clamp(0.0, 1.0);
        state.body_slip = v_right.atan2(v_forward.abs().max(0.1)) * slip_fade;
        let accel = (velocity - state.last_velocity) / dt / 9.81;
        state.last_velocity = velocity;
        let raw = Vec2::new(accel.dot(forward), accel.dot(right));
        state.accel = state.accel.lerp(raw, (dt * 10.0).min(1.0));

        // Gearbox and pedals.
        let (throttle, brake) = gearbox(spec, input, state, dt);
        // A dead engine drags.
        let (throttle, brake) = if state.power > 0.0 { (throttle * state.power, brake) } else { (0.0, brake.max(0.3)) };
        state.throttle = throttle;
        state.brake = brake;

        // Steering: the stick asks for a share of the tightest turn, the
        // countersteer assist turns the wheels toward where the car is going.
        // The rack follows the stick at a speed-dependent rate.
        let time = spec.steer_time * (v_forward.abs() / (100.0 / 3.6)).min(2.0);
        let rate = if input.steer.abs() < state.steer.abs() || input.steer * state.steer < 0.0 { 2.0 } else { 1.0 } / time.max(0.01);
        state.steer += (input.steer - state.steer).clamp(-rate * dt, rate * dt);
        let (asked, asked_yaw) = spec.steer_for(state.steer, v_forward);
        let assist = if v_forward > 0.0 { spec.countersteer * state.body_slip } else { 0.0 };
        let full = spec.steer_lock_deg.to_radians();
        let steer = (asked + assist + state.pull * (v_forward / 10.0).clamp(-1.0, 1.0)).clamp(-full, full);

        // Handbrake: rear side grip drops while held and comes back slowly.
        if input.handbrake > 0.5 {
            state.rear_grip = state.rear_grip.min(spec.handbrake_grip);
        } else {
            let rate = 1.0 / spec.handbrake_recovery.max(0.01);
            state.rear_grip = (state.rear_grip + rate * dt).min(1.0);
        }

        // Suspension: every wheel's ray, spring and damper.
        let mut compression = [0.0f32; 4];
        let mut contacts: [Option<(Vec3, Vec3)>; 4] = [None; 4];
        // How fast each spring is being compressed, m/s.
        let mut closing = [0.0f32; 4];
        for i in 0..4 {
            let anchor = pos + rot * (spec.mount(i) + Vec3::Y * (spec.bump_travel + RAY_HEADROOM));
            let rest = spec.bump_travel + RAY_HEADROOM + spec.wheel_radius;
            let reach = rest + spec.droop_travel;
            let hit = Dir3::new(-up)
                .ok()
                .and_then(|down| spatial.cast_ray(anchor, down, reach, true, &ground));
            match hit {
                Some(hit) => {
                    // A triangle seen from below gives its normal downward.
                    let normal = if hit.normal.dot(up) < 0.0 { -hit.normal } else { hit.normal };
                    let contact = anchor - up * hit.distance;
                    compression[i] = rest - hit.distance;
                    state.wheels[i].soft = meadows.get(hit.entity).is_ok_and(|m| m.grows(contact.xz()));
                    if state.wheels[i].soft {
                        // Uneven: tufts and ruts under the tyre.
                        let p = contact.xz() * 0.55;
                        compression[i] += MEADOW_ROUGH * (noise(p.x, p.y, 0, 7) + noise(p.x * 2.7, p.y * 2.7, 0, 8) - 1.0);
                    }
                    contacts[i] = Some((contact, normal));
                    // From the strut's own velocity against the surface it
                    // stands on: right from the first step of a landing, and
                    // without the spikes a difference of ray lengths has
                    // where the ground has an edge.
                    let v = forces.velocity_at_point(anchor);
                    closing[i] = -v.dot(normal) / up.dot(normal).max(0.5);
                }
                None => compression[i] = -spec.droop_travel,
            }
        }

        let mut loads = [0.0f32; 4];
        let mut thump = 0.0f32;
        for i in 0..4 {
            let Some((contact, _)) = contacts[i] else { continue };
            let corner_mass = spec.mass * spec.corner_share(i);
            let hz = if i < 2 { spec.spring_hz_front } else { spec.spring_hz_rear };
            let k = corner_mass * (TAU * hz).powi(2);
            let rate = closing[i];
            let ratio = if rate > 0.0 { spec.damping } else { spec.rebound_damping };
            let c = 2.0 * ratio * (k * corner_mass).sqrt();
            let bar = if i < 2 { spec.roll_bar_front } else { spec.roll_bar_rear };
            let other = compression[i ^ 1];
            let spring = corner_mass * g + k * compression[i] + bar * k * (compression[i] - other);
            // A damper pushed once per step overshoots and rings if it is
            // too stiff: never more than stops this corner within the step.
            let cap = corner_mass * rate.abs() / dt;
            let damper = (c * rate).clamp(-cap, cap);
            let past_bump = compression[i] - spec.bump_travel;
            let mut stop = 0.0;
            if past_bump > 0.0 {
                thump = thump.max(rate);
                stop = (BUMP_STOP * corner_mass * past_bump * (1.0 + BUMP_STOP_LOSS * rate)).max(0.0);
                // It is far stiffer than one step can follow: at most stop
                // this corner and let it part slowly, never throw it back.
                stop = stop.min(corner_mass * (rate + BUMP_STOP_PART).max(0.0) / dt);
            }
            loads[i] = (spring + damper + stop).max(0.0);
            forces.apply_force_at_point(up * loads[i], contact + up * spec.wheel_radius);
        }
        if thump > 1.0 && !state.bumped {
            state.thumps += 1;
            state.thump = thump;
        }
        state.bumped = thump > 0.0;

        // Tyres.
        let driven = [spec.drive_front * 0.5, spec.drive_front * 0.5, (1.0 - spec.drive_front) * 0.5, (1.0 - spec.drive_front) * 0.5];
        let mut driven_speed = 0.0;
        let mut driven_weight = 0.0;
        let drive_force = drive_force(spec, state, throttle);
        for i in 0..4 {
            let front = i < 2;
            let wheel_steer = if front { steer } else { 0.0 };
            let state_wheel = &mut state.wheels[i];
            state_wheel.steer = wheel_steer;
            state_wheel.compression = compression[i];
            let Some((contact, normal)) = contacts[i] else {
                state_wheel.grounded = false;
                state_wheel.soft = false;
                state_wheel.load = 0.0;
                state_wheel.usage = 0.0;
                state_wheel.force = Vec3::ZERO;
                state_wheel.spin_rate *= 1.0 - dt;
                state_wheel.spin = (state_wheel.spin + state_wheel.spin_rate * dt) % TAU;
                continue;
            };
            let load = loads[i];
            let corner_mass = spec.mass * spec.corner_share(i);
            let static_load = corner_mass * g;
            let grip_load = load.min(GRIP_LOAD_MAX * static_load);
            let heading = Quat::from_axis_angle(up, -wheel_steer) * forward;
            let along = (heading - normal * heading.dot(normal)).normalize_or_zero();
            let side = along.cross(normal);
            let v = forces.velocity_at_point(contact);
            let v_long = v.dot(along);
            let v_side = v.dot(side);

            let sensitivity = (1.0 - spec.load_sensitivity * (grip_load / static_load - 1.0)).clamp(0.5, 1.2);
            let mut mu = spec.grip * sensitivity * road;
            if !front {
                mu *= spec.grip_rear;
            }
            if state_wheel.soft {
                mu *= MEADOW_GRIP;
            }
            let limit = mu * grip_load;

            // Side force from the slip angle; never more than stops the
            // sideways motion within this step.
            let slip = v_side.atan2(v_long.abs().max(SLIP_SPEED_FLOOR));
            let mut side_share = spec.lateral_curve(slip);
            if !front {
                side_share *= state.rear_grip;
            }
            let stop_side = corner_mass * v_side.abs() / dt;
            let mut f_side = (-slip.signum() * side_share * limit).clamp(-stop_side, stop_side);

            // Driving, braking, rolling.
            let stop_long = corner_mass * v_long.abs() / dt;
            let mut f_long = drive_force * driven[i];
            f_long = f_long.clamp(-limit * spec.traction_limit, limit * spec.traction_limit);
            let brake_share = if front { spec.brake_bias } else { 1.0 - spec.brake_bias } * 0.5;
            let mut resist = brake * spec.brake_g * spec.mass * 9.81 * brake_share + spec.rolling_resistance * grip_load;
            if state_wheel.soft {
                resist += MEADOW_DRAG * grip_load;
            }
            if !front && input.handbrake > 0.5 {
                resist += 0.8 * limit;
            }
            f_long -= v_long.signum() * resist.min(stop_long);
            let long_asked = (f_long / limit.max(1.0)).abs();
            f_long = f_long.clamp(-limit, limit);

            // Driving or braking hard leaves less grip for the side.
            let side_limit = (limit * limit - spec.combined_slip * f_long * f_long).max(0.0).sqrt();
            let side_asked = (f_side / limit.max(1.0)).abs();
            f_side = f_side.clamp(-side_limit, side_limit);

            let force = along * f_long + side * f_side;
            let lever = (com - contact).dot(up).max(0.0) * spec.roll_center;
            forces.apply_force_at_point(force, contact + up * lever);

            if driven[i] > 0.0 {
                driven_speed += v_long * driven[i];
                driven_weight += driven[i];
            }
            let spinning = driven[i] > 0.0 && long_asked > 1.0;
            let locked = !front && input.handbrake > 0.5;
            state_wheel.spin_rate = if locked {
                0.0
            } else if spinning {
                v_long / spec.wheel_radius + 15.0 * throttle * state.gear.signum() as f32
            } else {
                v_long / spec.wheel_radius
            };
            state_wheel.spin = (state_wheel.spin + state_wheel.spin_rate * dt) % TAU;
            state_wheel.grounded = true;
            state_wheel.load = load;
            state_wheel.slip_angle = slip;
            state_wheel.usage = side_asked.hypot(long_asked);
            state_wheel.contact = inverse * (contact - pos);
            state_wheel.force = inverse * force;
        }

        // The engine follows the driven wheels; slipping clutch below 2000 rpm.
        let wheel_speed = if driven_weight > 0.0 { driven_speed / driven_weight } else { v_forward };
        let ratio = gear_ratio(spec, state.gear) * spec.final_drive;
        let wheel_rpm = (wheel_speed / spec.wheel_radius * ratio).abs() * 60.0 / TAU;
        let clutch = spec.idle_rpm + throttle * 1500.0;
        let target = wheel_rpm.max(clutch.min(spec.redline_rpm));
        let target = if state.power > 0.0 { target } else { 0.0 };
        state.rpm += (target - state.rpm) * (dt * 20.0).min(1.0);

        // Aero and extra gravity.
        let speed2 = v_forward * v_forward;
        forces.apply_force(-velocity * velocity.length() * spec.drag * (1.0 - DRAFT_HELPS * state.draft));

        // Boost: earned by sliding and by following closely, spent as push.
        let on_road = state.wheels.iter().filter(|w| w.grounded).count() >= 2;
        state.boosting = input.boost > 0.5 && state.boost > 0.0 && v_forward > 2.0 && on_road && state.power > 0.3;
        if state.boosting {
            state.boost = (state.boost - dt / spec.boost_time.max(0.1)).max(0.0);
            forces.apply_force(forward * spec.boost_push * spec.mass);
        } else if on_road && v_forward > 8.0 && !state.on_wall {
            let slide = ((state.body_slip.abs().to_degrees() - 8.0) / 16.0).clamp(0.0, 1.0);
            state.boost = (state.boost + (BOOST_REST + BOOST_SLIDE * slide + BOOST_DRAFT * state.draft) * dt).min(1.0);
        }
        let front_axle = pos + rot * Vec3::new(0.0, 0.0, spec.mount(0).z);
        let rear_axle = pos + rot * Vec3::new(0.0, 0.0, spec.mount(2).z);
        let down = -up * spec.downforce * speed2;
        forces.apply_force_at_point(down * spec.downforce_front, front_axle);
        forces.apply_force_at_point(down * (1.0 - spec.downforce_front), rear_axle);
        forces.apply_linear_acceleration(Vec3::NEG_Y * (g - 9.81));

        let grounded = contacts.iter().filter(|c| c.is_some()).count();
        let inertia = spec.inertia();
        if grounded == 0 {
            // In the air: turn back toward level, slowly.
            state.airborne += dt;
            let level = up.cross(Vec3::Y);
            let spin = forces.angular_velocity();
            let wobble = spin - up * spin.dot(up);
            let torque = (level * 6.0 - wobble * 2.5) * spec.air_control;
            forces.apply_torque(rot * (inertia * (inverse * torque)));
            state.yaw_target = state.yaw_rate;
        } else {
            state.airborne = 0.0;
            update_drift(spec, input, state, throttle, dt);
            let slip_rate = (state.body_slip - state.last_slip) / dt;
            if state.drift != 0.0 && spec.drift_assist > 0.0 {
                // Hold the slip angle the stick asks for: into the turn
                // for more angle, countersteer for less.
                let into = (-input.steer * state.drift).clamp(-1.0, 1.0);
                let wanted = state.drift * spec.drift_angle_deg.to_radians() * (0.6 + 0.4 * into);
                let error = state.body_slip - wanted;
                let kp = 30.0 * spec.drift_assist;
                let kd = 2.0 * kp.sqrt();
                let yaw_accel = -(kp * error + kd * slip_rate).clamp(-14.0, 14.0);
                forces.apply_torque(up * yaw_accel * inertia.y);
                let travel = velocity.normalize_or_zero();
                let push = spec.drift_keep_speed * throttle * spec.mass * g * spec.grip * state.body_slip.abs().sin();
                forces.apply_force(travel * push);
                state.yaw_target = state.yaw_rate;
                state.last_slip = state.body_slip;
                continue;
            }
            state.last_slip = state.body_slip;
            // Yaw stability: the car turns as fast as the stick asks for.
            // Rotation beyond that, in the same direction, is damped hard,
            // which is what keeps the car from swinging past the turn;
            // rotation short of it is helped along, more gently.
            let target = asked_yaw * (1.0 + spec.brake_turn * brake * state.steer.abs());
            state.yaw_target = target;
            let excess = state.yaw_rate - target;
            let handbrake = if input.handbrake > 0.5 { 0.2 } else { 1.0 };
            let fade = ((v_forward.abs() - 3.0) / 7.0).clamp(0.0, 1.0);
            let gain = if excess * state.yaw_rate > 0.0 { YAW_GAIN * spec.yaw_stability } else { YAW_GAIN * spec.turn_in };
            let mut yaw_accel = -excess * gain;
            // And body slip beyond a few degrees, outside a drift, is
            // turned back: what stops a slow spin after lifting mid-corner.
            let allow = 4f32.to_radians();
            let beyond = state.body_slip - state.body_slip.clamp(-allow, allow);
            if beyond != 0.0 {
                let growing = if slip_rate * beyond > 0.0 { slip_rate } else { 0.0 };
                yaw_accel -= (25.0 * beyond + 6.0 * growing) * spec.slip_stability;
            }
            forces.apply_torque(up * yaw_accel * inertia.y * handbrake * fade);
        }
    }
}

/// Makes hitting a wall a glance: it costs speed and pushes the car off,
/// instead of the solver's dead stop of the speed into the wall and the
/// hard spin from a corner taking the whole impact.
fn wall_glance(entity: Entity, collisions: &Collisions, bodies: &Query<&RigidBody>, state: &mut CarState, forces: &mut ForcesItem<'_, '_>) {
    // The wall's normal, pointing out of the wall toward the car.
    let mut out = Vec3::ZERO;
    for pair in collisions.collisions_with(entity) {
        if !pair.is_touching() {
            continue;
        }
        let (other, sign) = if pair.body1 == Some(entity) { (pair.body2, -1.0) } else { (pair.body1, 1.0) };
        if !other.and_then(|e| bodies.get(e).ok()).is_some_and(|b| b.is_static()) {
            continue;
        }
        for manifold in &pair.manifolds {
            let n = manifold.normal * sign;
            // Steep enough to be a wall, not the ground or a ramp, nor a
            // curved wall the car is driving up.
            if n.y.abs() < 0.6 && n.dot(forces.rotation() * Vec3::Y).abs() < 0.6 {
                out += n;
            }
        }
    }
    let touching = out != Vec3::ZERO;
    if touching {
        let out = Vec3::new(out.x, 0.0, out.z).normalize_or_zero();
        let rotation: Quat = forces.rotation();
        state.wall_side = if (rotation * Vec3::X).dot(out) > 0.0 { -1.0 } else { 1.0 };
        let velocity = forces.linear_velocity();
        if !state.on_wall {
            // The impact: what the car was doing the step before.
            let impact = (-state.last_velocity.dot(out)).max(0.0);
            state.wall_hits += 1;
            state.wall_hit = impact;
            let along = velocity - out * velocity.dot(out);
            let keep = (1.0 - WALL_SCRUB * impact / along.length().max(1.0)).clamp(0.3, 1.0);
            let bounce = (WALL_BOUNCE * impact).min(WALL_BOUNCE_MAX);
            let glanced = along * keep + out * bounce.max(velocity.dot(out));
            *forces.linear_velocity_mut() = glanced + Vec3::Y * velocity.y;
            let rot: Quat = forces.rotation();
            let forward = (rot * Vec3::NEG_Z).with_y(0.0).normalize_or_zero();
            let travel = glanced.with_y(0.0).normalize_or_zero();
            let turn = forward.cross(travel).y.atan2(forward.dot(travel));
            forces.angular_velocity_mut().y = turn / WALL_ALIGN_TIME;
        } else {
            // Scraping along: no grinding spin, and the nose is turned out
            // of the wall, so leaning on it slides instead of digging in.
            let spin = forces.angular_velocity();
            let forward = (rotation * Vec3::NEG_Z).with_y(0.0).normalize_or_zero();
            let into = -forward.dot(out);
            let along = (forward + out * into).normalize_or_zero();
            let turn = forward.cross(along).y;
            let nudge = if into > 0.0 && into < 0.85 { turn * WALL_NUDGE } else { 0.0 };
            forces.angular_velocity_mut().y = spin.y * 0.9 + nudge;
        }
    }
    state.on_wall = touching;
}

/// Starts and ends drifts.
fn update_drift(spec: &CarSpec, input: &CarInput, state: &mut CarState, throttle: f32, dt: f32) {
    let slip = state.body_slip;
    let slip_deg = slip.abs().to_degrees();
    let speed = state.speed;
    if state.drift == 0.0 {
        let handbrake = input.handbrake > 0.5 && input.steer.abs() > 0.3 && slip_deg > 3.0;
        let power = throttle > 0.5 && slip_deg > spec.drift_entry_deg;
        if speed > 10.0 && (handbrake || power) {
            state.drift = if slip != 0.0 { slip.signum() } else { -input.steer.signum() };
            state.drift_lift = 0.0;
        }
        return;
    }
    if throttle < 0.15 && input.handbrake < 0.5 {
        state.drift_lift += dt;
    } else {
        state.drift_lift = 0.0;
    }
    let flipped = slip.signum() != state.drift && slip_deg > 4.0;
    if speed < 8.0 || state.drift_lift > 0.25 || flipped || (slip_deg < 2.0 && input.handbrake < 0.5) {
        state.drift = 0.0;
    }
}

fn gear_ratio(spec: &CarSpec, gear: i32) -> f32 {
    match gear {
        g if g < 0 => -spec.reverse_ratio,
        g => spec.gears.get(g as usize - 1).copied().unwrap_or(1.0),
    }
}

/// Where the gearbox shifts up and down when all is calm, rpm.
const CALM_SHIFTS: (f32, f32) = (4200.0, 2000.0);

/// Picks the gear and returns the effective (throttle, brake): in reverse
/// the pedals swap, as in most racing games.
fn gearbox(spec: &CarSpec, input: &CarInput, state: &mut CarState, dt: f32) -> (f32, f32) {
    state.shift_timer = (state.shift_timer - dt).max(0.0);
    let speed = state.speed;
    if state.gear > 0 && speed < 0.5 && input.brake > 0.1 && input.throttle < 0.1 {
        state.gear = -1;
    } else if state.gear < 0 && speed > -0.5 && input.throttle > 0.1 {
        state.gear = 1;
    }
    let (shift_up, shift_down) = if input.calm { CALM_SHIFTS } else { (spec.shift_up_rpm, spec.shift_down_rpm) };
    if state.gear > 0 && state.shift_timer <= 0.0 {
        let top = spec.gears.len().max(1) as i32;
        let ratio = gear_ratio(spec, state.gear) * spec.final_drive;
        let rpm = speed / spec.wheel_radius * ratio * 60.0 / TAU;
        if rpm > shift_up && state.gear < top {
            state.gear += 1;
            state.shift_timer = spec.shift_time;
        } else if state.gear > 1 {
            let lower = gear_ratio(spec, state.gear - 1) * spec.final_drive;
            let rpm_lower = speed / spec.wheel_radius * lower * 60.0 / TAU;
            if rpm < shift_down && rpm_lower < shift_up - 600.0 {
                state.gear -= 1;
                state.shift_timer = spec.shift_time * 0.5;
            }
        }
    }
    state.gear = state.gear.min(spec.gears.len().max(1) as i32);
    if state.gear < 0 {
        (input.brake, input.throttle)
    } else {
        (input.throttle, input.brake)
    }
}

/// Total drive force at the contact patches, N, forward positive.
fn drive_force(spec: &CarSpec, state: &CarState, throttle: f32) -> f32 {
    let ratio = gear_ratio(spec, state.gear) * spec.final_drive;
    let to_force = ratio * spec.drivetrain_efficiency / spec.wheel_radius;
    if state.shift_timer > 0.0 {
        return 0.0;
    }
    if throttle > 0.02 {
        if state.rpm >= spec.redline_rpm {
            return 0.0;
        }
        spec.torque(state.rpm) * throttle * to_force
    } else {
        // Engine braking grows with revs.
        let share = (state.rpm / spec.redline_rpm).clamp(0.0, 1.0);
        -state.speed.signum() * spec.engine_brake * spec.mass * 9.81 * share * (state.speed.abs() / 3.0).min(1.0)
    }
}

/// The speed at which the engine hits the redline in a gear, m/s.
pub fn gear_top_speed(spec: &CarSpec, gear: i32) -> f32 {
    spec.redline_rpm * TAU / 60.0 / (gear_ratio(spec, gear) * spec.final_drive).abs() * spec.wheel_radius
}

#[allow(dead_code)]
pub fn kmh(ms: f32) -> f32 {
    ms * 3.6
}

#[allow(dead_code)]
pub fn deg(rad: f32) -> f32 {
    rad * 180.0 / PI
}
