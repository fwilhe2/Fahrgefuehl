//! Fireworks for who wins a race: over the road ahead, wherever one looks
//! when they go up.

use bevy::prelude::*;

use crate::{
    controls::Player,
    particles::Particles,
    race::{Phase, Race, Racer},
    sound::Booms,
    textures::hash,
};

pub struct FireworksPlugin;

impl Plugin for FireworksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, show);
    }
}

/// How long they go up, s, and how long one takes to get there.
const SHOW: f32 = 18.0;
const RISE: f32 = 1.1;
/// Sound is slower than light, m/s.
const SOUND: f32 = 340.0;

const COLORS: [Vec3; 5] = [Vec3::new(9.0, 5.2, 1.4), Vec3::new(9.0, 0.9, 0.7), Vec3::new(1.2, 7.5, 1.8), Vec3::new(1.6, 2.8, 9.5), Vec3::new(7.5, 1.6, 8.0)];

struct Shell {
    from: Vec3,
    to: Vec3,
    age: f32,
    color: Vec3,
}

#[derive(Default)]
struct Show {
    time: f32,
    next: f32,
    count: i32,
    up: Vec<Shell>,
    /// Seen but not heard yet: how long until then, and how loud.
    unheard: Vec<(f32, f32)>,
}

fn show(
    time: Res<Time>,
    race: Res<Race>,
    me: Query<&Racer, With<Player>>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    mut particles: ResMut<Particles>,
    mut booms: ResMut<Booms>,
    mut show: Local<Show>,
) {
    if race.phase != Phase::Finished || !me.single().is_ok_and(|r| r.place == 1) {
        *show = Show::default();
        return;
    }
    let (dt, show) = (time.delta_secs(), &mut *show);
    if dt <= 0.0 {
        return;
    }
    show.time += dt;
    show.next -= dt;
    if show.next <= 0.0 && show.time < SHOW {
        show.count += 1;
        let r = |k: u32| hash(show.count, k as i32, 1231);
        show.next = 0.2 + 0.6 * r(0);
        let ahead = camera.forward().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_Z);
        let far = 110.0 + 80.0 * r(1);
        let from = camera.translation() + (ahead + ahead.cross(Vec3::Y) * (r(2) - 0.5) * 0.9) * far - Vec3::Y * 3.0;
        let to = from + Vec3::new(8.0 * (r(3) - 0.5), far * (0.20 + 0.20 * r(4)), 8.0 * (r(5) - 0.5));
        show.up.push(Shell { from, to, age: 0.0, color: COLORS[(r(6) * COLORS.len() as f32) as usize % COLORS.len()] });
    }
    let eye = camera.translation();
    show.up.retain_mut(|shell| {
        shell.age += dt;
        let t = (shell.age / RISE).min(1.0);
        // Ever slower, as things thrown up are.
        let at = shell.from.lerp(shell.to, t * (2.0 - t));
        if t < 1.0 {
            particles.trail(at);
            return true;
        }
        particles.firework(at, shell.color);
        show.unheard.push((at.distance(eye) / SOUND, (110.0 / at.distance(eye).max(60.0)).min(1.0)));
        false
    });
    show.unheard.retain_mut(|(left, loud)| {
        *left -= dt;
        if *left <= 0.0 {
            booms.0 += 1;
            booms.1 = *loud;
        }
        *left > 0.0
    });
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// Only for the winner, for a while, and every one is heard.
    #[test]
    fn who_wins_gets_fireworks() {
        for place in [1, 2] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins).init_resource::<Particles>().init_resource::<Booms>().init_resource::<Race>().add_plugins(FireworksPlugin);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(1.0 / 60.0)));
            app.world_mut().spawn((Camera3d::default(), GlobalTransform::default()));
            app.world_mut().spawn((Player, Racer::at(place)));
            for _ in 0..120 {
                app.update();
            }
            assert_eq!(app.world().resource::<Booms>().0, 0, "not in the race");
            app.world_mut().resource_mut::<Race>().phase = Phase::Finished;
            for _ in 0..(SHOW * 60.0) as i32 + 180 {
                app.update();
            }
            let heard = app.world().resource::<Booms>().0;
            assert!(if place == 1 { (20..60).contains(&heard) } else { heard == 0 }, "{heard} for place {place}");
            for _ in 0..120 {
                app.update();
            }
            assert_eq!(app.world().resource::<Booms>().0, heard, "it ends");
        }
    }
}
