//! Keyboard and gamepad into one set of pedals and a wheel.
//!
//! The car only ever sees [`Controls`] (through its `CarInput`), never a key
//! or a button, so a replay or a bot can drive it the same way. Keys are
//! all-or-nothing, so they ramp: steering comes in over a fraction of a
//! second and returns faster. A gamepad stick gets a deadzone and a
//! response curve.
//!
//! The gamepad's buttons, by where they are on an Xbox pad: the triggers
//! are the pedals; what is needed in a bend is on the bumpers as well, so the
//! right thumb is free for the camera (see `view`): A or RB handbrake, B or
//! LB boost, Y back on the road, X jump, or on the autobahn the navigation,
//! Back the next camera, the left stick pressed flashes the headlights. The cross has what one sets while driving.

use bevy::{input::InputSystems, prelude::*};

use crate::car::CarInput;

#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Controls {
    pub throttle: f32,
    pub brake: f32,
    /// −1 left … +1 right.
    pub steer: f32,
    pub handbrake: f32,
    pub boost: f32,
    pub reset: bool,
    pub jump: bool,
    /// The headlights flash as long as it is held.
    pub flash: bool,
    pub gamepad: bool,
}

/// How raw input becomes [`Controls`]; on the tuning panel.
#[derive(Resource, Clone, Debug)]
pub struct InputTuning {
    pub deadzone: f32,
    /// Stick response: 1 linear, 2 square.
    pub steer_exponent: f32,
    /// Key steering: full lock in 1/rise seconds, back to centre in 1/fall.
    pub key_steer_rise: f32,
    pub key_steer_fall: f32,
    pub key_pedal_rise: f32,
    pub key_pedal_fall: f32,
}

impl Default for InputTuning {
    fn default() -> Self {
        Self {
            deadzone: 0.08,
            steer_exponent: 1.6,
            key_steer_rise: 7.0,
            key_steer_fall: 12.0,
            key_pedal_rise: 14.0,
            key_pedal_fall: 16.0,
        }
    }
}

/// The car the player drives.
#[derive(Component)]
pub struct Player;

/// Overrides input from the environment (`RACING_DRIVE=throttle=1,steer=0.3`),
/// for screenshots and recordings.
#[derive(Resource, Default)]
pub struct Autopilot(pub Option<Controls>);

/// The bot drives the player's car round the circuit (`B`, or
/// `RACING_DRIVE=bot`).
#[derive(Resource, Default)]
pub struct Bot(pub bool);

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Controls>()
            .init_resource::<InputTuning>()
            .insert_resource(Autopilot(autopilot_from_env()))
            .insert_resource(Bot(std::env::var("RACING_DRIVE").is_ok_and(|v| v == "bot")))
            .add_systems(PreUpdate, (read_input, crate::game::hands_off, hand_over).chain().after(InputSystems));
    }
}

fn autopilot_from_env() -> Option<Controls> {
    let text = std::env::var("RACING_DRIVE").ok().filter(|v| v != "bot")?;
    let mut controls = Controls::default();
    for pair in text.split(',') {
        let (key, value) = pair.split_once('=')?;
        let value: f32 = value.trim().parse().ok()?;
        match key.trim() {
            "throttle" => controls.throttle = value,
            "brake" => controls.brake = value,
            "steer" => controls.steer = value,
            "handbrake" => controls.handbrake = value,
            "boost" => controls.boost = value,
            _ => {}
        }
    }
    Some(controls)
}

fn approach(current: f32, target: f32, rise: f32, fall: f32, dt: f32) -> f32 {
    let rate = if target.abs() > current.abs() && target * current >= 0.0 { rise } else { fall };
    let step = rate * dt;
    current + (target - current).clamp(-step, step)
}

pub fn read_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    tuning: Res<InputTuning>,
    autopilot: Res<Autopilot>,
    mut bot: ResMut<Bot>,
    mut controls: ResMut<Controls>,
    mut keyboard: Local<Controls>,
) {
    let dt = time.delta_secs();
    let held = |a: KeyCode, b: KeyCode| (keys.pressed(a) || keys.pressed(b)) as i32 as f32;

    // Keyboard, ramped.
    let steer = held(KeyCode::KeyD, KeyCode::ArrowRight) - held(KeyCode::KeyA, KeyCode::ArrowLeft);
    keyboard.steer = approach(keyboard.steer, steer, tuning.key_steer_rise, tuning.key_steer_fall, dt);
    let throttle = held(KeyCode::KeyW, KeyCode::ArrowUp);
    keyboard.throttle = approach(keyboard.throttle, throttle, tuning.key_pedal_rise, tuning.key_pedal_fall, dt);
    let brake = held(KeyCode::KeyS, KeyCode::ArrowDown);
    keyboard.brake = approach(keyboard.brake, brake, tuning.key_pedal_rise, tuning.key_pedal_fall, dt);
    let handbrake = keys.pressed(KeyCode::Space) as i32 as f32;
    let mut reset = keys.just_pressed(KeyCode::KeyR);
    let mut jump = keys.just_pressed(KeyCode::KeyF);
    let mut flash = keys.pressed(KeyCode::KeyL);
    if keys.just_pressed(KeyCode::KeyB) {
        bot.0 = !bot.0;
    }

    // Gamepad: the first one that is connected.
    let mut pad = Controls::default();
    if let Some(gamepad) = gamepads.iter().next() {
        let dead = |v: f32| {
            let m = ((v.abs() - tuning.deadzone) / (1.0 - tuning.deadzone)).clamp(0.0, 1.0);
            m * v.signum()
        };
        let x = dead(gamepad.get(GamepadAxis::LeftStickX).unwrap_or(0.0));
        pad.steer = x.abs().powf(tuning.steer_exponent) * x.signum();
        pad.throttle = dead(gamepad.get(GamepadButton::RightTrigger2).unwrap_or(0.0));
        pad.brake = dead(gamepad.get(GamepadButton::LeftTrigger2).unwrap_or(0.0));
        let hand = gamepad.pressed(GamepadButton::South) || gamepad.pressed(GamepadButton::RightTrigger);
        pad.handbrake = hand as i32 as f32;
        pad.boost = (gamepad.pressed(GamepadButton::East) || gamepad.pressed(GamepadButton::LeftTrigger)) as i32 as f32;
        reset |= gamepad.just_pressed(GamepadButton::North);
        jump |= gamepad.just_pressed(GamepadButton::West);
        flash |= gamepad.pressed(GamepadButton::LeftThumb);
        pad.gamepad = pad.steer != 0.0 || pad.throttle > 0.0 || pad.brake > 0.0 || hand;
    }

    let keyboard_used = keyboard.steer != 0.0 || keyboard.throttle > 0.0 || keyboard.brake > 0.0;
    *controls = Controls {
        throttle: (keyboard.throttle + pad.throttle).min(1.0),
        brake: (keyboard.brake + pad.brake).min(1.0),
        steer: (keyboard.steer + pad.steer).clamp(-1.0, 1.0),
        handbrake: handbrake.max(pad.handbrake),
        boost: held(KeyCode::ShiftLeft, KeyCode::ShiftRight).max(pad.boost),
        reset: controls.reset || reset,
        jump: controls.jump || jump,
        flash,
        gamepad: if pad.gamepad { true } else if keyboard_used { false } else { controls.gamepad },
    };
    if let Some(auto) = autopilot.0 {
        *controls = Controls { reset: controls.reset, jump: controls.jump, flash, gamepad: false, ..auto };
    }
}

fn hand_over(mut controls: ResMut<Controls>, mut cars: Query<&mut CarInput, With<Player>>) {
    for mut input in &mut cars {
        input.throttle = controls.throttle;
        input.brake = controls.brake;
        input.steer = controls.steer;
        input.handbrake = controls.handbrake;
        input.boost = controls.boost;
        input.calm = false;
        input.reset |= controls.reset;
        input.jump |= controls.jump;
        input.flash = controls.flash;
    }
    controls.reset = false;
    controls.jump = false;
}
