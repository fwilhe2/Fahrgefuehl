//! Points for drifting, and the ghost of the best lap.

use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    bodywork::Livery,
    car::{CarSpec, CarState},
    circuit::LapTimer,
    controls::{Bot, Player},
    game::{Banner, Game, Mode},
    handling::Style,
    tracks::TRACKS,
};

/// The drift going on, and what drifts have brought so far.
#[derive(Resource, Default)]
pub struct Drifts {
    pub points: f32,
    /// Seconds this drift has lasted; the longer, the more each is worth.
    pub lasted: f32,
    /// Seconds since the car last slid.
    rest: f32,
    pub total: f32,
    pub best: f32,
    walls: u32,
}

impl Drifts {
    pub fn factor(&self) -> f32 {
        (1.0 + (self.lasted / 1.5).floor() * 0.5).min(5.0)
    }
}

/// How long after sliding a drift still counts as the same one, s.
const LINK: f32 = 0.9;

const GHOST_HZ: f32 = 30.0;
/// Where a circuit's best lap is kept.
fn file(track: usize, style: Style) -> String {
    let mut name = "saves/time-trial".to_string();
    if track > 0 {
        name = format!("{name}-{}", TRACKS[track].key);
    }
    // Every way of driving has its own record.
    if style != Style::default() {
        name = format!("{name}-{}", style.key());
    }
    name + ".ron"
}

/// Where a lap's car was, every 1/30 s.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Lap {
    time: f32,
    /// Position and rotation.
    poses: Vec<([f32; 3], [f32; 4])>,
}

#[derive(Resource, Default)]
pub struct Ghosts {
    /// Seconds behind the best lap at this place on the road.
    pub gap: Option<f32>,
    /// The circuit and handling the best lap is of, once looked up.
    of: Option<(usize, Style)>,
    best: Option<Lap>,
    current: Lap,
    laps: u32,
    /// The bot had the wheel in this lap: it doesn't count.
    helped: bool,
}

/// The see-through car that drives the best lap.
#[derive(Component)]
pub struct Ghost;

pub struct ScorePlugin;

impl Plugin for ScorePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drifts>()
            .init_resource::<Ghosts>()
            .add_systems(FixedUpdate, drifts.after(crate::car::drive))
            .add_systems(Update, ghost);
    }
}

fn drifts(time: Res<Time>, car: Single<&CarState, With<Player>>, mut drifts: ResMut<Drifts>, mut banner: ResMut<Banner>) {
    let dt = time.delta_secs();
    let slip = car.body_slip.abs().to_degrees();
    let sliding = slip > 9.0 && car.speed > 9.0 && car.airborne < 0.3;
    if car.wall_hits != drifts.walls {
        drifts.walls = car.wall_hits;
        if drifts.points > 50.0 {
            banner.say("DRIFT LOST", Color::srgb(1.0, 0.35, 0.3), 1.2);
        }
        (drifts.points, drifts.lasted) = (0.0, 0.0);
        return;
    }
    if sliding {
        drifts.rest = 0.0;
        drifts.lasted += dt;
        drifts.points += (slip.min(50.0) - 5.0) * car.speed * 0.16 * drifts.factor() * dt;
    } else if drifts.points > 0.0 {
        drifts.rest += dt;
        if drifts.rest > LINK {
            if drifts.points > 100.0 {
                banner.say(format!("DRIFT +{:.0}", drifts.points), Color::srgb(1.0, 0.8, 0.25), 1.6);
                drifts.total += drifts.points;
                drifts.best = drifts.best.max(drifts.points);
            }
            (drifts.points, drifts.lasted) = (0.0, 0.0);
        }
    }
}

/// Follows the player's laps in a time trial, keeps the best on disk, and
/// drives it as a ghost.
fn ghost(
    mut commands: Commands,
    game: Res<Game>,
    bot: Res<Bot>,
    mut ghosts: ResMut<Ghosts>,
    mut banner: ResMut<Banner>,
    car: Single<(&Transform, &LapTimer, &CarSpec, &CarState), With<Player>>,
    mut shown: Query<(Entity, &mut Transform, &mut Visibility, &mut CarState), (With<Ghost>, Without<Player>)>,
) {
    let (transform, timer, spec, state) = *car;
    if game.mode != Mode::TimeTrial {
        ghosts.current.poses.clear();
        ghosts.laps = 0;
        ghosts.gap = None;
        for (entity, ..) in &shown {
            commands.entity(entity).despawn();
        }
        return;
    }
    if ghosts.of != Some((game.track, game.style)) {
        let best = std::fs::read_to_string(file(game.track, game.style)).ok().and_then(|text| ron::from_str(&text).ok());
        *ghosts = Ghosts { best, of: Some((game.track, game.style)), ..default() };
    }
    // A scripted run may race its own ghost, but never your record.
    let scripted = std::env::var_os("RACING_DRIVE").is_some();
    ghosts.helped |= bot.0 && !scripted;
    // A lap just done?
    if timer.laps != ghosts.laps {
        ghosts.laps = timer.laps;
        let mut lap = std::mem::take(&mut ghosts.current);
        let helped = std::mem::replace(&mut ghosts.helped, bot.0 && !scripted);
        if timer.laps > 0
            && let Some(time) = timer.last
        {
            lap.time = time;
            let whole = lap.poses.len() as f32 > time * GHOST_HZ * 0.9;
            if whole && !helped && ghosts.best.as_ref().is_none_or(|b| time < b.time) {
                banner.say(format!("BEST LAP {}", crate::circuit::clock(time)), Color::srgb(0.45, 1.0, 0.55), 3.0);
                if !scripted
                    && let Err(e) = save(&lap, &file(game.track, game.style))
                {
                    warn!("could not save the best lap: {e}");
                }
                ghosts.best = Some(lap);
            }
        }
    }
    let Some(now) = timer.running() else {
        ghosts.current.poses.clear();
        return;
    };
    let due = (now * GHOST_HZ) as usize + 1;
    if ghosts.current.poses.len() > due + 5 {
        ghosts.current.poses.clear();
    }
    while ghosts.current.poses.len() < due {
        ghosts.current.poses.push((transform.translation.to_array(), transform.rotation.to_array()));
    }

    // When was the best lap here? Looked for five seconds either way.
    ghosts.gap = ghosts.best.as_ref().and_then(|best| {
        let from = due.saturating_sub(150);
        let near = best.poses.iter().enumerate().skip(from).take(300);
        let far = |p: &([f32; 3], [f32; 4])| Vec3::from_array(p.0).distance_squared(transform.translation);
        let (k, pose) = near.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        // Between poses: how far past that one, at the speed it had.
        let next = best.poses.get(k + 1)?;
        let step = Vec3::from_array(next.0) - Vec3::from_array(pose.0);
        let part = (transform.translation - Vec3::from_array(pose.0)).dot(step) / step.length_squared().max(1e-3);
        Some(now - (k as f32 + part.clamp(-1.0, 1.0)) / GHOST_HZ)
    });

    let Some(best) = &ghosts.best else { return };
    let Ok((_, mut at, mut visible, mut look)) = shown.single_mut() else {
        if shown.is_empty() {
            commands.spawn((Ghost, spec.clone(), CarState::default(), Livery { paint: Color::srgb(0.5, 0.8, 1.0), stripes: None, ghost: true }, Transform::from_xyz(0.0, -50.0, 0.0), Visibility::Hidden));
        }
        return;
    };
    let t = now * GHOST_HZ;
    let k = t as usize;
    let (Some(a), Some(b)) = (best.poses.get(k), best.poses.get(k + 1)) else {
        visible.set_if_neq(Visibility::Hidden);
        return;
    };
    let before = at.translation;
    at.translation = Vec3::from_array(a.0).lerp(Vec3::from_array(b.0), t.fract());
    at.rotation = Quat::from_array(a.1).slerp(Quat::from_array(b.1), t.fract());
    let rolled = before.distance(at.translation) / spec.wheel_radius;
    for (wheel, own) in look.wheels.iter_mut().zip(&state.wheels) {
        wheel.spin = (wheel.spin + rolled) % std::f32::consts::TAU;
        wheel.compression = 0.0 * own.compression;
    }
    // Not in the player's face.
    let close = at.translation.distance(transform.translation) < 3.5;
    visible.set_if_neq(if close { Visibility::Hidden } else { Visibility::Inherited });
}

fn save(lap: &Lap, path: &str) -> std::io::Result<()> {
    let path = Path::new(path);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, ron::to_string(lap).map_err(std::io::Error::other)?)
}

/// The best lap on record on a circuit.
pub fn record(track: usize, style: Style) -> Option<f32> {
    let text = std::fs::read_to_string(file(track, style)).ok()?;
    ron::from_str::<Lap>(&text).ok().map(|lap| lap.time)
}
