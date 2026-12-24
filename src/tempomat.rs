//! The tempomat, for driving down the autobahn at ease: it keeps the speed
//! set, never faster, and slower where the signs say so. One only steers.

use avian3d::prelude::{Position, Rotation};
use bevy::{input::keyboard::Key, prelude::*};

use crate::{
    autobahn::Road,
    car::{CarInput, CarState, drive, reset_cars},
    controls::{Bot, Controls, Player},
    game::{Banner, Game, Mode},
    navi::Navi,
    route::Way,
};

#[derive(Resource, Clone, Debug)]
pub struct Tempomat {
    pub on: bool,
    /// Never faster than this, km/h.
    pub kmh: u32,
    /// The driver braked, or has just got in: it waits for the throttle.
    pub resting: bool,
}

impl Default for Tempomat {
    fn default() -> Self {
        Self { on: false, kmh: 130, resting: true }
    }
}

impl Tempomat {
    pub const SLOWEST: u32 = 60;
    pub const FASTEST: u32 = 250;

    pub fn toggle(&mut self) {
        self.on = !self.on;
        self.resting = false;
    }

    /// Ten faster or slower; that turns it on, too.
    pub fn step(&mut self, by: i32) {
        self.kmh = (self.kmh as i32 + 10 * by).clamp(Self::SLOWEST as i32, Self::FASTEST as i32) as u32;
        if !self.on {
            self.toggle();
        }
    }
}

/// How gently it slows down for a limit ahead, m/s².
const EASE: f64 = 1.2;

/// As fast as one may be `s` metres along the road going `way`, m/s: what is
/// set, or the limit where that is lower. It falls ahead of a limit, so as
/// to be slow enough at the sign.
fn ceiling(road: &Way, s: f64, way: f64, kmh: u32) -> f32 {
    let mps = |kmh: u32| kmh as f64 / 3.6;
    let mut most = mps(road.limit(s / 1000.0).map_or(kmh, |limit| limit.min(kmh)));
    for &(from, to, limit) in &road.limits {
        let sign = if way > 0.0 { from } else { to } * 1000.0;
        let left = (sign - s) * way;
        if left > 0.0 {
            most = most.min((mps(limit).powi(2) + 2.0 * EASE * (left - 20.0).max(0.0)).sqrt());
        }
    }
    most as f32
}

pub struct TempomatPlugin;

impl Plugin for TempomatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tempomat>()
            .add_systems(FixedUpdate, keep.after(crate::autobahn::BotDrives).before(reset_cars).before(drive).run_if(resource_exists::<Road>))
            .add_systems(Update, set.run_if(resource_exists::<Game>.and_then(not(crate::picker::picking))));
    }
}

fn set(keys: Res<ButtonInput<KeyCode>>, signs: Res<ButtonInput<Key>>, pads: Query<&Gamepad>, game: Res<Game>, mut tempomat: ResMut<Tempomat>, mut banner: ResMut<Banner>) {
    if game.mode != Mode::Autobahn || game.paused {
        return;
    }
    let pad = |b: GamepadButton| pads.iter().any(|p| p.just_pressed(b));
    // By what is printed on the keys: it is elsewhere on every keyboard.
    let sign = |all: &[&str]| all.iter().any(|s| signs.just_pressed(Key::Character((*s).into())));
    if keys.just_pressed(KeyCode::KeyX) || pad(GamepadButton::DPadLeft) {
        tempomat.toggle();
    } else if sign(&["+", "="]) || keys.just_pressed(KeyCode::PageUp) || pad(GamepadButton::DPadUp) {
        tempomat.step(1);
    } else if sign(&["-", "_"]) || keys.just_pressed(KeyCode::PageDown) || pad(GamepadButton::DPadDown) {
        tempomat.step(-1);
    } else {
        return;
    }
    let words = if tempomat.on { format!("TEMPOMAT {}", tempomat.kmh) } else { "TEMPOMAT OFF".into() };
    banner.say(words, Color::srgb(0.55, 0.85, 1.0), 1.5);
}

/// The right foot. The driver's brake always goes first.
fn keep(
    time: Res<Time>,
    road: Res<Road>,
    navi: Res<Navi>,
    game: Option<Res<Game>>,
    controls: Option<Res<Controls>>,
    bot: Option<Res<Bot>>,
    mut tempomat: ResMut<Tempomat>,
    // The throttle that just holds the speed.
    mut holding: Local<f32>,
    mut cars: Query<(&CarState, &Position, &Rotation, &mut CarInput), With<Player>>,
) {
    if !tempomat.on || game.is_some_and(|g| g.mode != Mode::Autobahn) {
        *holding = 0.0;
        return;
    }
    let bot = bot.is_some_and(|b| b.0);
    let (throttle, brake) = controls.map_or((0.0, 0.0), |c| (c.throttle, c.brake));
    if !bot {
        if brake > 0.05 {
            tempomat.resting = true;
        } else if throttle > 0.05 {
            tempomat.resting = false;
        }
        if tempomat.resting {
            *holding = 0.0;
            return;
        }
    }
    for (state, at, rot, mut input) in &mut cars {
        let (s, way) = road.course(at.0, rot.0 * Vec3::NEG_Z);
        let mut most = ceiling(road.way, s, way, tempomat.kmh);
        // Slower round a slip road, and before the one to take.
        if let Some(calm) = road.calm(at.0, navi.exit(road.index()).filter(|_| navi.left < 600.0), 1.6) {
            most = most.min(calm);
        }
        let error = most - state.speed;
        if error.abs() < 3.0 {
            *holding = (*holding + 0.12 * error * time.delta_secs()).clamp(0.0, 1.0);
        }
        // It speeds up calmly, unless the driver wants it faster.
        let gas = (0.35 * error + *holding).clamp(0.0, throttle.max(0.65));
        let slow = (-0.1 * (error + 0.8)).clamp(0.0, 0.2);
        // The bot goes slower by itself behind others.
        (input.throttle, input.brake) = if bot { (input.throttle.min(gas), input.brake.max(slow)) } else { (gas, slow) };
        input.boost = 0.0;
        input.calm = error.abs() < 3.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route;

    #[test]
    fn the_lower_one_holds() {
        let road = &route::ways()[0];
        let kmh = |km: f64, way: f64, set: u32| (ceiling(road, km * 1000.0, way, set) * 3.6).round() as u32;
        assert_eq!(kmh(20.0, 1.0, 130), 130, "free road");
        assert_eq!(kmh(29.0, 1.0, 130), 120, "a limit of 120");
        assert_eq!(kmh(29.0, 1.0, 100), 100, "set lower than the limit");
        assert_eq!(kmh(33.0, 1.0, 250), 80, "the lowest of two");
        for limit in &road.limits {
            // At the sign one is slow enough, from either side.
            assert!(kmh(limit.0 - 0.001, 1.0, 250) <= limit.2 && kmh(limit.1 + 0.001, -1.0, 250) <= limit.2);
        }
        assert!(kmh(27.8, 1.0, 250) > 120 && kmh(27.8, -1.0, 250) == 250, "only ahead");
    }
}
