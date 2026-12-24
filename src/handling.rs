//! Four ways for the same car to drive, to change between while driving
//! (`H`, or right on the gamepad's cross): what one likes is easier to
//! point at than to describe.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    car::CarSpec,
    controls::Player,
    game::{Banner, Game, Mode},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Style {
    #[default]
    Balanced,
    Rails,
    Loose,
    Heavy,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Balanced, Style::Rails, Style::Loose, Style::Heavy];

    pub fn name(self) -> &'static str {
        match self {
            Style::Balanced => "Balanced",
            Style::Rails => "On rails",
            Style::Loose => "Loose",
            Style::Heavy => "Heavy",
        }
    }

    /// What to feel for.
    pub fn words(self) -> &'static str {
        match self {
            Style::Balanced => "grips well, slides when asked",
            Style::Rails => "goes where you point it, never slides by itself",
            Style::Loose => "the tail comes round easily, made for drifting",
            Style::Heavy => "close to a real car: weight, roll, brake early",
        }
    }

    /// For files.
    pub fn key(self) -> &'static str {
        match self {
            Style::Balanced => "balanced",
            Style::Rails => "rails",
            Style::Loose => "loose",
            Style::Heavy => "heavy",
        }
    }

    /// The car `base`, driving this way. The engine, the size and the weight
    /// stay: only what the hands feel is another.
    pub fn of(self, base: &CarSpec) -> CarSpec {
        let base = base.clone();
        match self {
            Style::Balanced => base,
            Style::Rails => CarSpec {
                grip: 2.3,
                grip_rear: 1.04,
                slide_grip: 0.92,
                combined_slip: 0.2,
                load_sensitivity: 0.05,
                roll_center: 0.75,
                spring_hz_front: 2.4,
                spring_hz_rear: 2.6,
                brake_g: 3.2,
                brake_turn: 0.35,
                steer_time: 0.05,
                countersteer: 0.8,
                turn_in: 1.2,
                yaw_stability: 5.0,
                slip_stability: 2.0,
                handbrake_grip: 0.55,
                handbrake_recovery: 0.3,
                drift_entry_deg: 25.0,
                ..base
            },
            Style::Loose => CarSpec {
                grip: 1.6,
                grip_rear: 0.90,
                slide_grip: 0.85,
                falloff_deg: 24.0,
                combined_slip: 0.7,
                traction_limit: 1.0,
                peak_torque: 540.0,
                steer_lock_deg: 40.0,
                countersteer: 0.7,
                turn_in: 0.7,
                yaw_stability: 1.6,
                slip_stability: 0.35,
                handbrake_grip: 0.25,
                handbrake_recovery: 0.9,
                drift_assist: 1.0,
                drift_angle_deg: 40.0,
                drift_entry_deg: 6.0,
                drift_keep_speed: 0.9,
                ..base
            },
            Style::Heavy => CarSpec {
                grip: 1.25,
                grip_rear: 1.0,
                slide_grip: 0.8,
                combined_slip: 0.8,
                gravity_scale: 1.15,
                roll_center: 0.2,
                spring_hz_front: 1.45,
                spring_hz_rear: 1.6,
                damping: 0.35,
                rebound_damping: 0.7,
                brake_g: 1.5,
                brake_turn: 0.1,
                steer_time: 0.2,
                countersteer: 0.35,
                turn_in: 0.2,
                yaw_stability: 1.6,
                slip_stability: 0.6,
                drift_assist: 0.35,
                drift_keep_speed: 0.3,
                boost_push: 4.0,
                ..base
            },
        }
    }

    pub fn named(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn step(self, by: i32) -> Self {
        let at = Self::ALL.iter().position(|s| *s == self).unwrap_or(0) as i32;
        Self::ALL[(at + by).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}

/// The car the styles are made from.
#[derive(Resource)]
struct Base(CarSpec);

pub struct HandlingPlugin {
    pub base: CarSpec,
}

impl Plugin for HandlingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Base(self.base.clone())).add_systems(Update, (switch.run_if(not(crate::picker::picking)), take).chain());
    }
}

fn switch(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mut game: ResMut<Game>, mut banner: ResMut<Banner>) {
    if game.mode == Mode::Menu || game.paused || game.results {
        return;
    }
    if keys.just_pressed(KeyCode::KeyH) || pads.iter().any(|p| p.just_pressed(GamepadButton::DPadRight)) {
        game.style = game.style.step(1);
        let style = game.style;
        banner.say(format!("{}\n{}", style.name(), style.words()), Color::srgb(0.55, 0.85, 1.0), 3.0);
    }
}

/// Makes the car drive so. What the tuning panel sets on top of it stays
/// until the next change.
fn take(game: Res<Game>, base: Res<Base>, mut cars: Query<&mut CarSpec, With<Player>>, mut done: Local<Option<Style>>) {
    if *done == Some(game.style) {
        return;
    }
    for mut spec in &mut cars {
        *spec = game.style.of(&base.0);
        *done = Some(game.style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_goes_through_all_and_comes_round() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<Banner>().insert_resource(Game { mode: Mode::Free, ..default() }).add_plugins(HandlingPlugin { base: CarSpec::default() });
        let car = app.world_mut().spawn((CarSpec::default(), Player)).id();
        let mut grips = Vec::new();
        for _ in 0..Style::ALL.len() {
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyH);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyH);
            keys.clear();
            grips.push(app.world().get::<CarSpec>(car).unwrap().grip);
            assert!(app.world().resource::<Banner>().left > 0.0);
        }
        assert_eq!(grips.last(), Some(&CarSpec::default().grip), "back where it began");
        grips.sort_by(f32::total_cmp);
        grips.dedup();
        assert_eq!(grips.len(), Style::ALL.len());
    }
}
