//! Cars break. A knock dents the body where it hit and costs some of the
//! car's health. First it steams, then it smokes and loses power, then it
//! smokes black and stutters; and when nothing is left it burns, and some
//! seconds later it blows up and stands there, black. Put back on the road
//! (`R`) it is as good as new.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    car::{CarState, drive, reset_cars},
    controls::Player,
    game::Banner,
    level::Level,
    particles::Particles,
    race::Rival,
    shapes::Shape,
    sound::Booms,
    textures::{hash, noise},
};

/// Slower knocks than this do nothing, m/s; every one faster costs so much
/// of the health.
const HARMLESS: f32 = 2.5;
const COST: f32 = 0.020;
/// Below these it steams, smokes and stutters.
pub const STEAMS: f32 = 0.65;
pub const SMOKES: f32 = 0.45;
pub const STUTTERS: f32 = 0.22;
/// From the first flame to the bang, s.
const FUSE: f32 = 5.0;
/// The bang throws what is this near, m.
const BLAST: f32 = 14.0;
/// Dents a body remembers, and how deep they get, m.
const DENTS: usize = 14;
const DEEP: f32 = 0.42;

/// Pushed in there, in the car's frame, so far.
#[derive(Clone, Copy, Debug)]
pub struct Dent {
    at: Vec3,
    push: Vec3,
}

#[derive(Component, Clone, Debug)]
pub struct Damage {
    /// 1 new, 0 done for.
    pub health: f32,
    pub dents: Vec<Dent>,
    /// It burns: until the bang, s.
    pub fire: Option<f32>,
    pub burnt: bool,
    /// How much of a knock it takes: 1 the player's car.
    pub frail: f32,
    /// A bent axle pulls to one side, rad.
    pull: f32,
    /// Changes whenever its looks do.
    pub version: u32,
    /// Smoke still owed.
    owed: f32,
    age: f32,
    /// Driven like this, s: when it stutters.
    clock: f32,
}

impl Default for Damage {
    fn default() -> Self {
        Self { health: 1.0, dents: Vec::new(), fire: None, burnt: false, frail: 1.0, pull: 0.0, version: 0, owed: 0.0, age: 0.0, clock: 0.0 }
    }
}

impl Damage {
    /// A new car that takes this much of a knock.
    pub fn of(frail: f32) -> Self {
        Self { frail, ..default() }
    }

    /// What a drive depends on, for a recording, and a car like that again.
    pub fn wear(&self) -> [f32; 3] {
        [self.health, self.pull, self.clock]
    }

    pub fn worn([health, pull, clock]: [f32; 3], version: u32) -> Self {
        Self { health, pull, clock, version, ..default() }
    }

    /// Hit at a point, toward somewhere (both in the car's frame), and how
    /// much that changed its speed, m/s.
    pub fn hit(&mut self, at: Vec3, toward: Vec3, hard: f32, hurts: bool) {
        if hard < HARMLESS {
            return;
        }
        if hurts && !self.burnt {
            self.health = (self.health - (hard - HARMLESS) * COST * self.frail).max(0.0);
            // Hard, and near a wheel.
            if hard > 7.0 && at.z.abs() > 0.8 && at.x.abs() > 0.4 {
                self.pull = (self.pull + at.x.signum() * 0.0012 * hard).clamp(-0.03, 0.03);
            }
            if self.health <= 0.0 && self.fire.is_none() {
                self.fire = Some(FUSE);
            }
        }
        let push = toward.normalize_or_zero() * (0.022 * hard).clamp(0.04, 0.34);
        self.version += 1;
        if let Some(near) = self.dents.iter_mut().find(|d| d.at.distance(at) < 0.45) {
            near.push = (near.push + push * 0.7).clamp_length_max(DEEP);
            return;
        }
        if self.dents.len() >= DENTS {
            // The smallest makes room.
            let small = self.dents.iter().enumerate().min_by(|a, b| a.1.push.length().total_cmp(&b.1.push.length())).unwrap().0;
            self.dents.swap_remove(small);
        }
        self.dents.push(Dent { at, push });
    }

    /// What the engine still gives, 0 to 1.
    fn power(&self) -> f32 {
        if self.fire.is_some() || self.burnt {
            return 0.0;
        }
        let gives = if self.health > SMOKES { 1.0 } else { 0.5 + 0.5 * self.health / SMOKES };
        // It misses now and then.
        if self.health < STUTTERS && noise(self.clock * 5.0, 0.5, 0, 31) > 0.62 { gives * 0.15 } else { gives }
    }

    /// How far a point of the body is pushed in.
    fn moved(&self, p: Vec3) -> Vec3 {
        let mut all = Vec3::ZERO;
        for (n, dent) in self.dents.iter().enumerate() {
            let deep = dent.push.length();
            let near = 1.0 - p.distance(dent.at) / (0.55 + 1.7 * deep);
            if near > 0.0 {
                // Sheet metal folds.
                let fold = 0.55 + 0.9 * noise(p.x * 6.0 + p.y * 9.0, p.z * 7.0 - p.y * 5.0, 0, 60 + n as u32);
                all += dent.push * (near * near * (3.0 - 2.0 * near) * fold);
            }
        }
        all.clamp_length_max(DEEP)
    }

    /// Whether the lamp there still is one.
    pub fn lamp(&self, at: Vec3) -> bool {
        !self.burnt && self.moved(at).length() < 0.07
    }

    /// The body as it looks now.
    pub fn bent(&self, shape: &Shape) -> Shape {
        const E: f32 = 0.03;
        let mut all = shape.clone();
        for i in 0..all.positions.len() {
            let p = Vec3::from_array(all.positions[i]);
            let moved = self.moved(p);
            let far = moved.length();
            let mut shade = if self.burnt { 0.05 + 0.05 * noise(p.x * 5.0, p.z * 5.0 + p.y * 3.0, 0, 77) } else { 1.0 };
            if far > 1e-3 {
                all.positions[i] = (p + moved).to_array();
                let n = Vec3::from_array(all.normals[i]);
                let slope = Vec3::new(self.moved(p + Vec3::X * E).dot(n), self.moved(p + Vec3::Y * E).dot(n), self.moved(p + Vec3::Z * E).dot(n)) - moved.dot(n);
                all.normals[i] = (n - slope / E).normalize_or(n).to_array();
                // The paint is off there.
                shade *= 1.0 - 0.55 * (far / 0.16).min(1.0);
            }
            for c in &mut all.colors[i][..3] {
                *c *= shade;
            }
        }
        all
    }
}

/// The same shape in triangles no longer than `most`, so that it can bend.
pub fn finer(shape: &Shape, most: f32) -> Shape {
    let mut all = shape.clone();
    let mut left: Vec<[u32; 3]> = all.indices.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
    all.indices.clear();
    while let Some(t) = left.pop() {
        let p = t.map(|i| Vec3::from_array(all.positions[i as usize]));
        let long = [p[0].distance(p[1]), p[1].distance(p[2]), p[2].distance(p[0])];
        let k = (0..3).max_by(|a, b| long[*a].total_cmp(&long[*b])).unwrap();
        if long[k] <= most {
            all.indices.extend(t);
            continue;
        }
        // Halved across its longest side.
        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let (i, j, m) = (a as usize, b as usize, all.positions.len() as u32);
        let half3 = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|n| (a[n] + b[n]) / 2.0);
        all.positions.push(half3(all.positions[i], all.positions[j]));
        all.normals.push(all.normals[i]);
        all.colors.push(all.colors[i]);
        all.uvs.push(std::array::from_fn(|n| (all.uvs[i][n] + all.uvs[j][n]) / 2.0));
        left.extend([[a, m, c], [m, b, c]]);
    }
    all
}

pub struct DamagePlugin;

impl Plugin for DamagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Blasts>().add_systems(FixedUpdate, (repair.before(reset_cars), (struck, burn).chain().after(reset_cars).before(drive)));
    }
}

/// What one sees and reads of it.
pub struct DamageLooksPlugin;

impl Plugin for DamageLooksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (staged, smoke, tell).chain());
    }
}

/// Where something has just blown up.
#[derive(Resource, Default)]
struct Blasts(Vec<Vec3>);

/// Back on the road it is as good as new.
fn repair(mut cars: Query<(&crate::car::CarInput, &mut Damage)>) {
    for (input, mut damage) in &mut cars {
        if input.reset {
            *damage = Damage { version: damage.version + 1, frail: damage.frail, ..default() };
        }
    }
}

/// Finds out who ran into what, from what the last step had to push.
fn struck(collisions: Collisions, level: Option<Res<Level>>, mut cars: Query<(Entity, &mut Damage, &Position, &Rotation, &Mass, Has<Rival>)>) {
    // Football is rough: there it only leaves dents.
    let hurts = level.is_none_or(|l| *l != Level::Stadium);
    for (entity, mut damage, pos, rot, mass, rival) in &mut cars {
        for pair in collisions.collisions_with(entity) {
            let push = pair.max_normal_impulse();
            let hard = push.length() / mass.0;
            if hard < HARMLESS {
                continue;
            }
            // The middle of where they touch, by how hard.
            let points = pair.manifolds.iter().flat_map(|m| &m.points);
            let (sum, all) = points.fold((Vec3::ZERO, 0.0), |(sum, all), p| (sum + p.point * p.normal_impulse, all + p.normal_impulse));
            if all <= 0.0 {
                continue;
            }
            // The impulse is that on the second body.
            let push = if pair.body1 == Some(entity) { -push } else { push };
            let (at, toward) = (rot.0.inverse() * (sum / all - pos.0), rot.0.inverse() * push);
            if damage.frail == 1.0 && rival {
                damage.frail = 0.4;
            }
            if std::env::var_os("RACING_TRACE").is_some() {
                println!("knock: {hard:.1} m/s at {at:.1}, health {:.2}", damage.health);
            }
            damage.hit(at, toward, hard, hurts);
        }
    }
}

/// The engine feels it; and fire burns down to the bang.
fn burn(
    time: Res<Time>,
    mut blasts: ResMut<Blasts>,
    mut cars: Query<(Entity, &mut Damage, Option<&mut CarState>)>,
    mut bodies: Query<(Entity, &RigidBody, &Position, &mut LinearVelocity, &mut AngularVelocity)>,
) {
    let mut bangs = Vec::new();
    for (entity, mut damage, state) in &mut cars {
        // By its own clock, so that a recorded drive stutters the same again.
        damage.bypass_change_detection().clock += time.delta_secs();
        let bang = match &mut damage.fire {
            Some(left) => {
                *left -= time.delta_secs();
                *left <= 0.0
            }
            None => false,
        };
        if bang {
            (damage.fire, damage.burnt, damage.version) = (None, true, damage.version + 1);
            bangs.push(entity);
        }
        if let Some(mut state) = state {
            (state.power, state.pull) = (damage.power(), damage.pull);
            if bang {
                // To be heard and felt.
                state.wall_hits += 1;
                state.wall_hit = 20.0;
                state.thumps += 1;
                state.thump = 14.0;
            }
        }
    }
    for car in bangs {
        let Ok(middle) = bodies.get(car).map(|b| b.2.0) else { continue };
        blasts.0.push(middle);
        for (entity, body, at, mut velocity, mut spin) in &mut bodies {
            let off = at.0 - middle;
            let near = 1.0 - off.length() / BLAST;
            if !body.is_dynamic() || near <= 0.0 {
                continue;
            }
            let r = |n: i32| hash(n, (middle.x * 10.0) as i32, 71) - 0.5;
            if entity == car {
                velocity.0 += Vec3::Y * 5.5;
                spin.0 += Vec3::new(3.0 * r(1), 2.0 * r(2), 3.5 * r(3));
            } else {
                velocity.0 += (off.normalize_or(Vec3::Y) + Vec3::Y * 0.5) * 9.0 * near;
            }
        }
    }
}

/// `RACING_DAMAGE=0.3`: the car begins with that much health left, dented all
/// round; 0 and it burns. Not at once: whoever is put on the road is new.
fn staged(time: Res<Time>, mut done: Local<bool>, mut cars: Query<&mut Damage, With<Player>>) {
    let Some(health) = std::env::var("RACING_DAMAGE").ok().filter(|_| !*done && time.elapsed_secs() > 0.5).and_then(|v| v.parse::<f32>().ok()) else { return };
    for mut damage in &mut cars {
        *done = true;
        for (at, toward, hard) in [(Vec3::new(0.7, 0.1, -2.1), Vec3::new(-0.3, 0.0, 1.0), 13.0), (Vec3::new(-0.95, 0.1, 0.3), Vec3::X, 9.0), (Vec3::new(-0.6, 0.15, 2.1), Vec3::new(0.2, 0.0, -1.0), 12.0), (Vec3::new(0.95, 0.0, 1.0), Vec3::NEG_X, 8.0)] {
            damage.hit(at, toward, hard, false);
        }
        damage.health = health;
        if health <= 0.0 {
            damage.fire = Some(FUSE);
        }
    }
}

/// Steam, smoke, flames, and the bang.
fn smoke(
    time: Res<Time>,
    particles: Option<ResMut<Particles>>,
    mut booms: Option<ResMut<Booms>>,
    eyes: Query<&GlobalTransform, With<Camera3d>>,
    mut blasts: ResMut<Blasts>,
    mut cars: Query<(Entity, &mut Damage, &GlobalTransform, &LinearVelocity, &ColliderAabb)>,
    mut seen: Local<Vec<(Entity, u32)>>,
) {
    let Some(mut particles) = particles else { return };
    for at in blasts.0.drain(..) {
        particles.bang(at);
        if let (Some(booms), Some(eye)) = (&mut booms, eyes.iter().next()) {
            booms.bang(25.0 / eye.translation().distance(at).max(1.0));
        }
    }
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    // Splinters fly at every new dent.
    seen.retain(|(e, _)| cars.contains(*e));
    for (entity, damage, transform, velocity, _) in &cars {
        let k = seen.iter().position(|s| s.0 == entity).unwrap_or_else(|| {
            seen.push((entity, 0));
            seen.len() - 1
        });
        if damage.version > seen[k].1 && !damage.burnt && let Some(dent) = damage.dents.last() {
            particles.splinters(transform.transform_point(dent.at), velocity.0, (dent.push.length() * 90.0) as usize);
        }
        seen[k].1 = damage.version;
    }
    for (_, mut damage, transform, velocity, space) in &mut cars {
        let damage = damage.bypass_change_detection();
        damage.age = if damage.burnt { damage.age + dt } else { 0.0 };
        // How much a second, and how dark.
        let (rate, dark) = match damage.health {
            _ if damage.burnt => (16.0 * (1.0 - damage.age / 45.0).max(0.0), 0.93),
            _ if damage.fire.is_some() => (22.0, 0.93),
            h if h < STUTTERS => (18.0, 0.88),
            h if h < SMOKES => (13.0, 0.55),
            h if h < STEAMS => (8.0, 0.05),
            _ => continue,
        };
        damage.owed += rate * dt;
        // Out from under the bonnet.
        let long = (space.max - space.min).length().min(12.0) * 0.30;
        let flames = damage.fire.is_some() || (damage.burnt && damage.age < 12.0);
        while damage.owed >= 1.0 {
            damage.owed -= 1.0;
            let front = if damage.burnt { 0.2 } else { 1.0 };
            particles.smoke(transform.transform_point(Vec3::new(0.0, 0.25, -long * front)), velocity.0, dark);
            if flames {
                for _ in 0..3 {
                    particles.flame(transform.transform_point(Vec3::new(0.0, 0.2, -long * front)), velocity.0);
                }
            }
        }
    }
}

/// Says so when it gets serious.
fn tell(cars: Query<&Damage, With<Player>>, mut banner: ResMut<Banner>, mut told: Local<u8>) {
    let Ok(damage) = cars.single() else { return };
    let now = if damage.burnt {
        3
    } else if damage.fire.is_some() {
        2
    } else {
        (damage.health < SMOKES) as u8
    };
    if now > *told {
        let (words, seconds) = match now {
            1 => ("ENGINE DAMAGED", 2.0),
            2 => ("ON FIRE!", 4.0),
            _ => ("WRECKED\nR: as good as new", 600.0),
        };
        banner.say(words, Color::srgb(1.0, 0.42, 0.18), seconds);
    } else if now < *told && *told == 3 {
        banner.left = 0.0;
    }
    *told = now;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{car::{CarInput, CarSpec, Layer, PHYSICS_HZ, car_bundle}, circuit::LapTimer};

    /// A flat place with a wall across at −`far` m, and a car that drives at it.
    fn app(speed: f32, far: f32) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, crate::SimPlugin)).insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / PHYSICS_HZ)));
        app.add_plugins(DamageLooksPlugin).init_resource::<Particles>().init_resource::<Banner>();
        let layers = CollisionLayers::new(Layer::Static, LayerMask::ALL);
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(400.0, 1.0, 400.0), layers, Transform::from_xyz(0.0, -0.5, 0.0)));
        app.world_mut().spawn((RigidBody::Static, Collider::cuboid(400.0, 6.0, 1.0), layers, Transform::from_xyz(0.0, 3.0, -far)));
        let car = app.world_mut().spawn((car_bundle(CarSpec::default(), Transform::from_xyz(0.0, 0.7, 0.0)), LapTimer::default(), Player, LinearVelocity(Vec3::NEG_Z * speed))).id();
        app.finish();
        app.cleanup();
        (app, car)
    }

    #[test]
    fn a_wall_leaves_its_mark() {
        let mut before = 1.0;
        for speed in [5.0, 12.0, 25.0, 40.0] {
            let (mut app, car) = app(speed, 8.0);
            for _ in 0..(3.0 * PHYSICS_HZ) as usize {
                app.update();
            }
            let damage = app.world().get::<Damage>(car).unwrap();
            println!("{:.0} km/h into a wall: health {:.2}, {} dents, {:?}", speed * 3.6, damage.health, damage.dents.len(), damage.dents.first());
            assert!(damage.health < before && !damage.dents.is_empty(), "{speed} m/s: {damage:?}");
            assert!(damage.dents[0].at.z < -1.5 && damage.dents[0].push.z > 0.0, "the nose is pushed back: {:?}", damage.dents[0]);
            before = damage.health;
        }
        assert!((0.02..0.5).contains(&before), "one crash hardly leaves anything, a second one does for it: {before}");
    }

    /// Done for: it burns, blows up, and drives no more until it is reset.
    #[test]
    fn it_breaks_down_and_is_mended() {
        let (mut app, car) = app(0.0, 150.0);
        let drive = |app: &mut App, seconds: f64| {
            for _ in 0..(seconds * PHYSICS_HZ) as usize {
                app.world_mut().get_mut::<CarInput>(car).unwrap().throttle = 1.0;
                app.update();
            }
            app.world().get::<CarState>(car).unwrap().speed
        };
        assert!(drive(&mut app, 1.5) > 5.0, "it drives");
        app.world_mut().get_mut::<Damage>(car).unwrap().hit(Vec3::new(0.0, 0.0, -2.1), Vec3::Z, 80.0, true);
        assert!(app.world().get::<Damage>(car).unwrap().fire.is_some());
        drive(&mut app, FUSE as f64 + 0.2);
        assert!(app.world().get::<Damage>(car).unwrap().burnt, "it blew up");
        assert!(drive(&mut app, 5.0).abs() < 0.5, "a wreck stands");
        app.world_mut().get_mut::<CarInput>(car).unwrap().reset = true;
        app.update();
        let damage = app.world().get::<Damage>(car).unwrap();
        assert!(damage.health == 1.0 && !damage.burnt && damage.dents.is_empty(), "as new: {damage:?}");
        assert!(drive(&mut app, 2.5) > 5.0, "and it drives again");
    }

    /// The looks go with the rest of the game: smoke, flames and the words.
    #[test]
    fn it_smokes_and_says_so() {
        let (mut app, car) = app(0.0, 150.0);
        app.update();
        assert!(app.world().resource::<Banner>().text.is_empty());
        app.world_mut().get_mut::<Damage>(car).unwrap().hit(Vec3::new(0.0, 0.0, -2.1), Vec3::Z, 80.0, true);
        for _ in 0..(0.5 * PHYSICS_HZ) as usize {
            app.update();
        }
        assert!(app.world().resource::<Banner>().text.contains("FIRE"));
        for _ in 0..(5.0 * PHYSICS_HZ) as usize {
            app.update();
        }
        assert!(app.world().resource::<Banner>().text.contains("WRECKED"));
    }

    #[test]
    fn a_dent_is_where_it_was_hit() {
        let mut shape = Shape::default();
        shape.cuboid(Transform::default(), Vec3::new(1.9, 1.0, 4.4), Vec3::ONE);
        let mut damage = Damage::default();
        damage.hit(Vec3::new(0.95, 0.5, -2.2), Vec3::Z, 15.0, true);
        let bent = damage.bent(&shape);
        for (p, q) in shape.positions.iter().zip(&bent.positions) {
            let far = Vec3::from_array(*p).distance(Vec3::from_array(*q));
            assert!(if p[0] > 0.0 && p[1] > 0.0 && p[2] < 0.0 { far > 0.1 } else { far < 0.35 }, "{p:?} moved {far}");
        }
        assert!(bent.normals.iter().all(|n| (Vec3::from_array(*n).length() - 1.0).abs() < 1e-3));
        assert!(!damage.lamp(Vec3::new(0.66, 0.05, -2.2)) && damage.lamp(Vec3::new(-0.66, 0.05, -2.2)));
    }
}
