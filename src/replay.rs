//! Input recording and replay: the car only ever sees its `CarInput`, so
//! a drive is the inputs of every physics step plus where it started.
//! Replay the same drive with another tuning and compare.
//!
//! `F5` starts and stops recording (saved to `replays/`), `F6` replays the
//! last one, `RACING_REPLAY=replays/x.ron` replays one from the start, and
//! `fahrgefuehl bench-replay replays/x.ron [preset]` drives it headless.

use std::path::{Path, PathBuf};

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    car::{CarInput, CarState, PHYSICS_HZ, drive, reset_cars},
    circuit::LapTimer,
    controls::Player,
    damage::Damage,
};

pub const REPLAY_DIR: &str = "replays";

/// One drive.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Recording {
    pub hz: f64,
    /// Position, rotation (x, y, z, w), velocity and spin at the start.
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub velocity: [f32; 3],
    pub spin: [f32; 3],
    pub steps: u32,
    /// From this step on: throttle, brake, steer, handbrake, reset (0 or
    /// 1). Only when something changes.
    pub inputs: Vec<(u32, [f32; 5])>,
    /// From this step on, whether boost is asked for; and the charge at
    /// the start.
    #[serde(default)]
    pub boosts: Vec<(u32, bool)>,
    #[serde(default)]
    pub charge: f32,
    /// How damaged the car was, if it was.
    #[serde(default)]
    pub wear: Option<[f32; 3]>,
}

impl Recording {
    /// The input at a step.
    pub fn input(&self, step: u32) -> Option<CarInput> {
        if step >= self.steps {
            return None;
        }
        let at = self.inputs.partition_point(|(s, _)| *s <= step);
        let [throttle, brake, steer, handbrake, reset] = self.inputs.get(at.checked_sub(1)?)?.1;
        // A reset happens on its own step only.
        let reset = reset > 0.5 && self.inputs[at - 1].0 == step;
        let boost = self.boosts.partition_point(|(s, _)| *s <= step).checked_sub(1).is_some_and(|k| self.boosts[k].1) as i32 as f32;
        Some(CarInput { throttle, brake, steer, handbrake, boost, calm: false, reset, jump: false, flash: false })
    }

    fn push(&mut self, input: &CarInput) {
        let values = [input.throttle, input.brake, input.steer, input.handbrake, input.reset as i32 as f32];
        let changed = self.inputs.last().is_none_or(|(_, last)| last.iter().zip(&values).any(|(a, b)| (a - b).abs() > 1e-3));
        if changed {
            self.inputs.push((self.steps, values));
        }
        self.steps += 1;
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        ron::from_str(&text).map_err(|e| e.to_string())
    }

    fn save(&self) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(REPLAY_DIR)?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let path = Path::new(REPLAY_DIR).join(format!("drive-{stamp}.ron"));
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default().compact_arrays(true)).map_err(std::io::Error::other)?;
        std::fs::write(&path, text)?;
        Ok(path)
    }

    /// Puts a car where the recording starts.
    pub fn place(&self, pos: &mut Position, rot: &mut Rotation, lin: &mut LinearVelocity, ang: &mut AngularVelocity, state: &mut CarState, damage: &mut Damage) {
        pos.0 = Vec3::from_array(self.position);
        rot.0 = Quat::from_array(self.rotation).normalize();
        lin.0 = Vec3::from_array(self.velocity);
        ang.0 = Vec3::from_array(self.spin);
        *state = CarState::default();
        state.boost = self.charge;
        *damage = Damage::worn(self.wear.unwrap_or([1.0, 0.0, 0.0]), damage.version + 1);
    }
}

/// What is being recorded or played, for the player's car.
#[derive(Resource, Default)]
pub struct Tape {
    pub recording: Option<Recording>,
    pub playing: Option<(Recording, u32)>,
    pub last: Option<Recording>,
    /// Place the car at the start of what is to be played, next step.
    rewind: bool,
}

pub struct ReplayPlugin;

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        let mut tape = Tape::default();
        if let Ok(path) = std::env::var("RACING_REPLAY") {
            match Recording::load(Path::new(&path)) {
                Ok(recording) => {
                    tape.playing = Some((recording, 0));
                    tape.rewind = true;
                }
                Err(e) => eprintln!("could not load replay {path}: {e}"),
            }
        }
        app.insert_resource(tape)
            .add_systems(Update, keys)
            .add_systems(FixedUpdate, tape_step.after(crate::circuit::bot_drives).before(crate::circuit::reset_onto_road).before(reset_cars).before(drive));
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut tape: ResMut<Tape>, car: Single<(&Position, &Rotation, &LinearVelocity, &AngularVelocity, &CarState, &Damage), With<Player>>) {
    if keys.just_pressed(KeyCode::F5) {
        if let Some(recording) = tape.recording.take() {
            match recording.save() {
                Ok(path) => info!("replay: saved {} steps to {}", recording.steps, path.display()),
                Err(e) => error!("replay: could not save: {e}"),
            }
            tape.last = Some(recording);
        } else {
            let (pos, rot, lin, ang, state, damage) = *car;
            tape.playing = None;
            tape.recording = Some(Recording {
                hz: PHYSICS_HZ,
                position: pos.0.to_array(),
                rotation: rot.0.to_array(),
                velocity: lin.0.to_array(),
                spin: ang.0.to_array(),
                charge: state.boost,
                wear: Some(damage.wear()),
                ..default()
            });
        }
    }
    if keys.just_pressed(KeyCode::F6)
        && tape.recording.is_none()
        && let Some(last) = tape.last.clone().or_else(|| tape.playing.as_ref().map(|p| p.0.clone()))
    {
        tape.playing = Some((last, 0));
        tape.rewind = true;
    }
}

/// Records the step's input, or plays it.
fn tape_step(
    mut tape: ResMut<Tape>,
    mut cars: Query<
        (&mut CarInput, &mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut CarState, &mut Damage, &mut Transform, Option<&mut LapTimer>),
        With<Player>,
    >,
) {
    let Ok((mut input, mut pos, mut rot, mut lin, mut ang, mut state, mut damage, mut transform, timer)) = cars.single_mut() else { return };
    let tape = &mut *tape;
    if let Some(recording) = &mut tape.recording {
        recording.push(&input);
    }
    if tape.rewind {
        tape.rewind = false;
        if let Some((recording, _)) = &tape.playing {
            recording.place(&mut pos, &mut rot, &mut lin, &mut ang, &mut state, &mut damage);
            // A car spawned this frame has its Transform copied over its
            // Position by the physics: move both.
            transform.translation = pos.0;
            transform.rotation = rot.0;
            if let Some(mut timer) = timer {
                *timer = LapTimer::default();
            }
        }
    }
    if let Some((recording, step)) = &mut tape.playing {
        match recording.input(*step) {
            Some(played) => *input = played,
            None => {
                tape.last = Some(recording.clone());
                tape.playing = None;
                return;
            }
        }
        *step += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_come_back_as_recorded() {
        let mut recording = Recording::default();
        let inputs = [
            CarInput { throttle: 1.0, ..default() },
            CarInput { throttle: 1.0, ..default() },
            CarInput { throttle: 0.5, steer: -0.3, reset: true, ..default() },
            CarInput { throttle: 0.5, steer: -0.3, ..default() },
        ];
        for input in &inputs {
            recording.push(input);
        }
        assert_eq!(recording.inputs.len(), 3);
        for (k, input) in inputs.iter().enumerate() {
            let back = recording.input(k as u32).unwrap();
            assert_eq!((back.throttle, back.steer, back.reset), (input.throttle, input.steer, input.reset));
        }
        assert!(recording.input(4).is_none());
    }
}
