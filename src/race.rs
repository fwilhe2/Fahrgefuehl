//! A race against five rivals: the grid, the countdown, who is where, the
//! slipstream, and how the rivals drive.
//!
//! The rivals are the same cars with the same physics, driven by the same
//! pilot as the bot, each a little different in pace. They look for a way
//! past whoever is in front, leave room beside them, and let up a little
//! when far ahead of the player and push when far behind.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    bodywork::Livery,
    car::{CarInput, CarSpec, CarState, RoadGrip, car_bundle, drive, reset_cars},
    circuit::{Aim, Circuit, LapTimer, STEP, WIDTH, pilot},
    controls::Player,
    damage::Damage,
};

/// Seconds from the grid to green.
pub const COUNTDOWN: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Phase {
    /// No race: driving alone.
    #[default]
    Off,
    /// Seconds left on the grid.
    Countdown(f32),
    Racing,
    /// The player is home; the others drive on.
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Skill {
    Easy,
    #[default]
    Medium,
    Hard,
}

impl Skill {
    pub const ALL: [Skill; 3] = [Skill::Easy, Skill::Medium, Skill::Hard];

    fn pace(self) -> f32 {
        match self {
            Skill::Easy => 0.80,
            Skill::Medium => 0.88,
            Skill::Hard => 0.965,
        }
    }

    /// How much pace a rival gives up when far ahead of the player, and
    /// finds when far behind.
    fn band(self) -> (f32, f32) {
        match self {
            Skill::Easy => (0.09, 0.02),
            Skill::Medium => (0.07, 0.03),
            Skill::Hard => (0.04, 0.03),
        }
    }
}

#[derive(Resource)]
pub struct Race {
    pub phase: Phase,
    /// Seconds since green.
    pub clock: f32,
    pub laps: u32,
    pub skill: Skill,
    /// Not one race but a cup, and how that stands.
    pub cup: bool,
    pub standing: Standing,
    /// The best place in a cup so far, against each strength; 0 is none yet.
    pub cups: [usize; Skill::ALL.len()],
}

impl Default for Race {
    fn default() -> Self {
        Self { phase: Phase::Off, clock: 0.0, laps: 3, skill: Skill::default(), cup: false, standing: Standing::default(), cups: default() }
    }
}

impl Race {
    /// The race of the cup that is on, from 0, if it is one.
    pub fn round(&self) -> Option<usize> {
        self.cup.then_some(self.standing.round)
    }

    /// The best place in a cup against rivals like these.
    pub fn best(&mut self) -> &mut usize {
        &mut self.cups[Skill::ALL.iter().position(|s| *s == self.skill).unwrap_or(0)]
    }

    /// The cup is over, and one came in at that place.
    pub fn note(&mut self, place: usize) {
        let best = self.best();
        *best = if *best == 0 { place } else { place.min(*best) };
    }
}

/// What a place is worth in a cup, the first first.
pub const POINTS: [u32; RIVALS.len() + 1] = [10, 7, 5, 3, 2, 1];

/// A cup: one race on every circuit, in their order.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Standing {
    pub round: usize,
    /// From the races before this one; the player's last.
    points: [u32; RIVALS.len() + 1],
    /// The circuit that was chosen before it.
    pub home: usize,
}

impl Standing {
    /// Nothing driven yet; `home` is the circuit chosen before.
    pub fn new(home: usize) -> Self {
        Self { home, ..default() }
    }

    /// With what this race brings as things are.
    pub fn points(&self, racer: &Racer) -> u32 {
        let slot = RIVALS.iter().position(|r| r.0 == racer.name).unwrap_or(RIVALS.len());
        self.points[slot] + racer.place.checked_sub(1).and_then(|k| POINTS.get(k)).unwrap_or(&0)
    }

    /// On to the next race, with the points from this one.
    pub fn next<'a>(&mut self, racers: impl Iterator<Item = &'a Racer>) {
        let mut points = self.points;
        for racer in racers {
            points[RIVALS.iter().position(|r| r.0 == racer.name).unwrap_or(RIVALS.len())] = self.points(racer);
        }
        self.points = points;
        self.round += 1;
    }

    /// Who leads comes first; with as many points, who was ahead last.
    pub fn order(&self, a: &Racer, b: &Racer) -> std::cmp::Ordering {
        self.points(b).cmp(&self.points(a)).then(a.place.cmp(&b.place))
    }
}

/// A car taking part.
#[derive(Component, Clone, Debug)]
pub struct Racer {
    pub name: &'static str,
    /// Metres driven past the start line; negative on the grid.
    pub progress: f32,
    from_line: f32,
    /// 1 is leading.
    pub place: usize,
    /// Its time, once it is home.
    pub finish: Option<f32>,
}

#[cfg(test)]
impl Racer {
    pub fn at(place: usize) -> Self {
        Racer { name: "You", progress: 0.0, from_line: 0.0, place, finish: None }
    }
}

/// A computer driver.
#[derive(Component, Clone, Debug, Default)]
pub struct Rival {
    /// Against the others, around 1.
    talent: f32,
    /// Metres off the racing line: where it is going, and where it is.
    want: f32,
    offset: f32,
    stuck: f32,
}

/// Name, talent, paint, stripes.
const RIVALS: [(&str, f32, [f32; 3], Option<[f32; 3]>); 5] = [
    ("Ada", 1.020, [0.02, 0.16, 0.42], Some([0.92, 0.92, 0.90])),
    ("Bruno", 1.008, [0.95, 0.62, 0.02], None),
    ("Cleo", 0.995, [0.80, 0.82, 0.84], Some([0.05, 0.05, 0.06])),
    ("Dario", 0.980, [0.03, 0.27, 0.13], Some([0.95, 0.72, 0.08])),
    ("Edda", 0.962, [0.34, 0.06, 0.38], None),
];

pub struct RacePlugin;

impl Plugin for RacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Race>().add_systems(
            FixedUpdate,
            (
                (rivals_drive, slipstream, hold_on_grid).chain().after(crate::circuit::bot_drives).before(crate::circuit::reset_onto_road).before(reset_cars),
                (follow_race, places).chain().after(drive),
            ),
        );
    }
}

/// Where the car in a grid slot stands; 0 is at the front.
fn grid(circuit: &Circuit, slot: usize) -> Transform {
    let metres = -12.6 - 8.0 * slot as f32;
    let mut pose = circuit.along(metres);
    let u = if slot.is_multiple_of(2) { -3.0 } else { 3.0 };
    pose.translation = circuit.at_line(metres).across(u, 0.66);
    pose
}

/// Lines everyone up: the player last, the rivals in front, fastest first.
pub fn start(world: &mut World) {
    stop(world);
    let circuit = world.resource::<Circuit>();
    let poses: Vec<Transform> = (0..=RIVALS.len()).map(|slot| grid(circuit, slot)).collect();
    let length = circuit.length;
    let racer = |name, pose: &Transform, circuit: &Circuit| {
        let from_line = circuit.from_line(circuit.nearest(pose.translation, None).0);
        Racer { name, progress: from_line - length, from_line, place: 0, finish: None }
    };
    let racers: Vec<Racer> = poses.iter().enumerate().map(|(k, p)| racer(RIVALS.get(k).map_or("You", |r| r.0), p, circuit)).collect();
    let mut players = world.query_filtered::<(Entity, &CarSpec), With<Player>>();
    let Some((player, spec)) = players.iter(world).next().map(|(e, s)| (e, s.clone())) else { return };

    for (slot, &(_, talent, paint, stripes)) in RIVALS.iter().enumerate() {
        let color = |[r, g, b]: [f32; 3]| Color::srgb(r, g, b);
        world.spawn((
            car_bundle(spec.clone(), poses[slot]),
            LapTimer::default(),
            racers[slot].clone(),
            Rival { talent, want: 0.0, offset: 0.0, stuck: 0.0 },
            Livery { paint: color(paint), stripes: stripes.map(color), ghost: false },
        ));
    }
    let last = RIVALS.len();
    place(world, player, poses[last]);
    world.entity_mut(player).insert(racers[last].clone());
    let mut race = world.resource_mut::<Race>();
    race.phase = Phase::Countdown(COUNTDOWN);
    race.clock = 0.0;
}

/// Sends the rivals home.
pub fn stop(world: &mut World) {
    let mut cars = world.query_filtered::<Entity, With<Rival>>();
    for entity in cars.iter(world).collect::<Vec<_>>() {
        world.entity_mut(entity).despawn();
    }
    let mut racers = world.query_filtered::<Entity, With<Racer>>();
    for entity in racers.iter(world).collect::<Vec<_>>() {
        world.entity_mut(entity).remove::<Racer>();
    }
    world.resource_mut::<Race>().phase = Phase::Off;
}

/// Puts a car somewhere, standing, as if new.
pub fn place(world: &mut World, car: Entity, pose: Transform) {
    let mut car = world.entity_mut(car);
    if let Some(mut pos) = car.get_mut::<Position>() {
        pos.0 = pose.translation;
    }
    if let Some(mut rot) = car.get_mut::<Rotation>() {
        rot.0 = pose.rotation;
    }
    car.insert((pose, LinearVelocity::ZERO, AngularVelocity::ZERO, CarState::default(), CarInput::default(), Damage::default(), LapTimer::default()));
}

fn hold_on_grid(time: Res<Time>, mut race: ResMut<Race>, mut cars: Query<(&mut CarInput, &mut LinearVelocity), With<Racer>>) {
    let Phase::Countdown(left) = race.phase else { return };
    let left = left - time.delta_secs();
    if left <= 0.0 {
        race.phase = Phase::Racing;
        return;
    }
    race.phase = Phase::Countdown(left);
    for (mut input, mut velocity) in &mut cars {
        // Revving is allowed, going is not.
        *input = CarInput { throttle: input.throttle, ..default() };
        (velocity.0.x, velocity.0.z) = (0.0, 0.0);
    }
}

fn rivals_drive(
    time: Res<Time>,
    race: Res<Race>,
    circuit: Option<Res<Circuit>>,
    road: Option<Res<RoadGrip>>,
    mut cars: Query<(Entity, &CarSpec, &CarState, &Position, &Rotation, &LapTimer, &Racer, &mut CarInput, Option<&mut Rival>)>,
) {
    let Some(circuit) = circuit else { return };
    if race.phase == Phase::Off {
        return;
    }
    let dt = time.delta_secs();
    struct Other {
        entity: Entity,
        progress: f32,
        lateral: f32,
        speed: f32,
        rival: bool,
    }
    let others: Vec<Other> = cars
        .iter()
        .map(|(entity, _, state, pos, _, timer, racer, _, rival)| {
            let (i, _) = circuit.nearest(pos.0, timer.at);
            let sample = &circuit.samples[i];
            Other { entity, progress: racer.progress, lateral: (pos.0 - sample.pos).dot(sample.right), speed: state.speed, rival: rival.is_some() }
        })
        .collect();
    let player = others.iter().find(|o| !o.rival).map(|o| o.progress);
    let length = circuit.length;
    // Corner speed goes with the root of the grip.
    let careful = road.map_or(1.0, |r| r.0.sqrt() * 0.985);

    let (ease, push) = race.skill.band();

    for (entity, spec, state, pos, rot, timer, racer, mut input, rival) in &mut cars {
        let Some(mut rival) = rival else { continue };
        let me = others.iter().find(|o| o.entity == entity).unwrap();
        let i = circuit.nearest(pos.0, timer.at).0;
        // How far ahead another car is on the road, whatever lap it is on.
        let ahead_by = |o: &Other| (o.progress - me.progress + length / 2.0).rem_euclid(length) - length / 2.0;
        let mut want = 0.0f32;
        let mut limit = f32::MAX;
        const APART: f32 = 2.5;
        let edge = WIDTH / 2.0 - 1.5;
        let mut nearest = f32::MAX;
        for o in others.iter().filter(|o| o.entity != entity) {
            let gap = ahead_by(o);
            let closing = me.speed - o.speed;
            if gap > 4.5 && gap < 12.0 + 2.2 * closing.max(0.0) && gap < nearest {
                // In front, soon: is it where I am going?
                let there = circuit.wrap(i as isize + (gap / STEP) as isize);
                let line = circuit.ideal[there];
                if (o.lateral - (line + rival.offset)).abs() < APART || (o.lateral - me.lateral).abs() < APART {
                    nearest = gap;
                    let sides = [o.lateral - APART - 0.3, o.lateral + APART + 0.3].into_iter().filter(|u| u.abs() < edge);
                    // The side nearer to where I already am.
                    match sides.min_by(|a, b| (a - me.lateral).abs().total_cmp(&(b - me.lateral).abs())) {
                        Some(u) => want = u - line,
                        None => limit = limit.min(o.speed),
                    }
                    // Not out from behind it yet: don't run into it.
                    if (o.lateral - me.lateral).abs() < 2.0 && gap < 7.5 + 0.5 * closing.max(0.0) {
                        limit = limit.min(o.speed + 0.5);
                    }
                }
            } else if gap.abs() <= 4.5 && (o.lateral - me.lateral).abs() < APART + 0.4 {
                // Beside me: leave it room.
                nearest = 0.0;
                let away = if me.lateral >= o.lateral { APART + 0.4 } else { -APART - 0.4 };
                want = (o.lateral + away).clamp(-edge, edge) - circuit.ideal[i];
            }
        }
        rival.want = want;
        let step = 3.2 * dt;
        rival.offset += (rival.want - rival.offset).clamp(-step, step);

        // Close to the player at both ends of the field.
        let lead = player.map_or(0.0, |p| me.progress - p);
        let band = if racer.finish.is_some() { 0.0 } else { -(lead / 160.0).clamp(-1.0, 1.0) * if lead > 0.0 { ease } else { push } };
        let pace = (race.skill.pace() * rival.talent + band) * careful;
        let aim = Aim { offset: rival.offset, pace: if racer.finish.is_some() { 0.7 } else { pace }, limit };
        let reset = input.reset;
        *input = pilot(&circuit, spec, state, pos.0, rot.0, timer.at, aim);
        input.reset = reset;
        // Boost out of slow corners, when there is enough and room for it.
        let clear = circuit.plan[circuit.wrap(i as isize + 45)] > state.speed + 8.0;
        let enough = if state.boosting { 0.05 } else { 0.6 };
        if clear && state.boost > enough && nearest > 14.0 && race.phase != Phase::Finished && race.clock > 6.0 {
            input.boost = 1.0;
        }

        // Stuck, or facing the wrong way: back onto the road.
        let wrong = (rot.0 * Vec3::NEG_Z).dot(circuit.samples[i].forward) < -0.2;
        let going = matches!(race.phase, Phase::Racing | Phase::Finished);
        rival.stuck = if going && (state.speed < 2.0 || wrong) { rival.stuck + dt } else { 0.0 };
        if rival.stuck > 2.5 {
            input.reset = true;
            rival.stuck = 0.0;
        }
    }
}

/// Behind another car, near and in line with it, the air is thinner.
fn slipstream(mut cars: Query<(Entity, &Position, &Rotation, &mut CarState)>) {
    let all: Vec<(Entity, Vec3, Vec3, f32)> = cars.iter().map(|(e, p, r, s)| (e, p.0, r.0 * Vec3::NEG_Z, s.speed)).collect();
    if all.len() < 2 {
        return;
    }
    for (entity, pos, _, mut state) in &mut cars {
        let mut most = 0.0f32;
        for (other, at, forward, speed) in &all {
            if *other == entity || *speed < 20.0 {
                continue;
            }
            let back = (at - pos.0).dot(*forward);
            let aside = (pos.0 - at).reject_from(*forward).length();
            if back > 3.0 {
                most = most.max((1.0 - (back - 8.0).max(0.0) / 24.0).clamp(0.0, 1.0) * (1.0 - (aside - 1.0).max(0.0) / 1.6).clamp(0.0, 1.0));
            }
        }
        state.draft += (most - state.draft) * 0.03;
    }
}

/// How far everyone has come, and who is home.
fn follow_race(time: Res<Time>, circuit: Option<Res<Circuit>>, mut race: ResMut<Race>, mut cars: Query<(&LapTimer, &Position, &mut Racer, Has<Player>)>) {
    let Some(circuit) = circuit else { return };
    if !matches!(race.phase, Phase::Racing | Phase::Finished) {
        return;
    }
    race.clock += time.delta_secs();
    for (timer, pos, mut racer, player) in &mut cars {
        let Some(i) = timer.at else { continue };
        // Between samples too: races are closer than two metres.
        let now = circuit.from_line(i) + (pos.0 - circuit.samples[i].pos).dot(circuit.samples[i].forward);
        let step = (now - racer.from_line + circuit.length / 2.0).rem_euclid(circuit.length) - circuit.length / 2.0;
        racer.from_line = now;
        racer.progress += step;
        if racer.finish.is_none() && racer.progress >= race.laps as f32 * circuit.length {
            racer.finish = Some(race.clock);
            if player {
                race.phase = Phase::Finished;
            }
        }
    }
}

fn places(race: Res<Race>, mut cars: Query<&mut Racer>) {
    if race.phase == Phase::Off {
        return;
    }
    let mut order: Vec<_> = cars.iter_mut().collect();
    order.sort_by(|a, b| {
        let key = |r: &Racer| r.finish.unwrap_or(f32::MAX);
        key(a).total_cmp(&key(b)).then(b.progress.total_cmp(&a.progress))
    });
    for (k, racer) in order.iter_mut().enumerate() {
        if racer.place != k + 1 {
            racer.place = k + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's physics without a window, a player's car on the grid.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, crate::SimPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / crate::car::PHYSICS_HZ)));
        crate::track::spawn_ground(&mut app.world_mut().commands(), true);
        let circuit = Circuit::build();
        crate::circuit::spawn_circuit(&mut app.world_mut().commands(), &circuit);
        let grid = circuit.grid();
        app.insert_resource(circuit);
        app.world_mut().spawn((car_bundle(CarSpec::default(), grid), LapTimer::default(), Player));
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    fn count<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> usize {
        app.world_mut().query_filtered::<(), F>().iter(app.world()).count()
    }

    #[test]
    fn a_cup_adds_up() {
        let racers = |order: [&'static str; 6]| order.iter().enumerate().map(|(k, name)| Racer { name, progress: 0.0, from_line: 0.0, place: k + 1, finish: None }).collect::<Vec<_>>();
        let mut cup = Standing::default();
        let first = racers(["Ada", "You", "Bruno", "Cleo", "Dario", "Edda"]);
        cup.next(first.iter());
        let mut second = racers(["You", "Bruno", "Edda", "Ada", "Cleo", "Dario"]);
        assert_eq!((cup.round, cup.points(&second[0]), cup.points(&second[3])), (1, 17, 13));
        second.sort_by(|a, b| cup.order(a, b));
        // Edda has as many as Cleo, and came in before.
        assert_eq!(second.iter().map(|r| r.name).collect::<Vec<_>>(), ["You", "Ada", "Bruno", "Edda", "Cleo", "Dario"]);
        assert_eq!(second.iter().map(|r| cup.points(r)).sum::<u32>(), 2 * POINTS.iter().sum::<u32>());
    }

    #[test]
    fn a_race_can_be_started_again_and_left() {
        let mut app = app();
        start(app.world_mut());
        for _ in 0..60 {
            app.update();
        }
        assert_eq!((count::<With<Racer>>(&mut app), count::<With<Rival>>(&mut app)), (6, 5));
        start(app.world_mut());
        assert_eq!((count::<With<Racer>>(&mut app), count::<With<Rival>>(&mut app)), (6, 5));
        stop(app.world_mut());
        app.update();
        assert_eq!((count::<With<Racer>>(&mut app), count::<With<Rival>>(&mut app)), (0, 0));
    }

    #[test]
    fn nobody_moves_before_green_and_everybody_after() {
        let mut app = app();
        start(app.world_mut());
        let places = |app: &mut App| app.world_mut().query_filtered::<&Position, With<Rival>>().iter(app.world()).map(|p| p.0).collect::<Vec<_>>();
        app.update();
        let grid = places(&mut app);
        for _ in 0..(COUNTDOWN * 0.9 * 120.0) as usize {
            app.update();
        }
        for (a, b) in grid.iter().zip(places(&mut app)) {
            assert!((*a - b).with_y(0.0).length() < 0.2, "crept from {a} to {b}");
        }
        for _ in 0..5 * 120 {
            app.update();
        }
        for (a, b) in grid.iter().zip(places(&mut app)) {
            assert!((*a - b).with_y(0.0).length() > 20.0, "still at {b}");
        }
    }
}
