//! The time of day and the weather. On the autobahn both go on by themselves:
//! the sun rises and sets where it does in Germany in May, a day lasts 48
//! minutes, and fronts pass over the country: clouds gather before it rains,
//! the road gets wet and dries again, and on clear mornings there is mist.
//! Elsewhere they stay as the [`Mood`] says.
//!
//! What the sky looks like then is up to `sky`.

use std::f32::consts::{PI, TAU};

use avian3d::prelude::Position;
use bevy::prelude::*;

use crate::{
    autobahn::Road,
    controls::Player,
    game::Game,
    sky::Mood,
    textures::noise,
};

/// How long an hour lasts, s.
const HOUR: f32 = 120.0;
/// The sun's declination, about the 20th of May, and what the clocks are
/// ahead of Greenwich, h.
const DECLINATION: f32 = 0.349;
const CLOCK: f32 = 2.0;

#[derive(Resource, Clone, Debug)]
pub struct Weather {
    /// Since midnight of the first day, h: goes on past 24.
    pub time: f64,
    /// How much of the sky is under cloud, how hard it rains, how thick the
    /// mist is, and how wet the road: 0 to 1 each.
    pub cover: f32,
    pub rain: f32,
    pub mist: f32,
    pub wet: f32,
    /// Toward the sun and the moon, in the world.
    pub sun: Vec3,
    pub moon: Vec3,
    /// How far the clouds have drifted.
    pub drift: Vec2,
    /// Which weather there is this time.
    seed: u32,
    /// Always so, for pictures.
    fixed: Option<Sort>,
    /// The headlights where nothing changes, lm.
    beam: Option<f32>,
}

impl Default for Weather {
    fn default() -> Self {
        Self::still(Mood::default())
    }
}

/// A sort of weather: cover, rain and mist.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sort {
    cover: f32,
    rain: f32,
    mist: f32,
}

impl Sort {
    fn named(name: &str) -> Option<Self> {
        let (cover, rain, mist) = match name {
            "clear" => (0.1, 0.0, 0.0),
            "cloudy" => (0.5, 0.0, 0.0),
            "overcast" => (1.0, 0.0, 0.0),
            "rain" => (1.0, 0.6, 0.0),
            "storm" => (1.0, 1.0, 0.1),
            "fog" => (0.35, 0.0, 1.0),
            _ => return None,
        };
        Some(Self { cover, rain, mist })
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The weather at an hour and a place. Fronts are a slow noise in time that
/// moves east along with it, so one can drive out of the rain or into it: the
/// higher, the more cloud, and at the top of it the rain.
fn front(time: f64, (east, north): (f32, f32), seed: u32) -> Sort {
    let x = (time / 3.2) as f32 - 0.55 * east + 7.0;
    let y = 0.7 * north;
    let low = 0.62 * noise(x, y, 0, seed) + 0.26 * noise(2.1 * x, 2.0 * y, 0, seed + 1) + 0.12 * noise(5.3 * x, 5.0 * y, 0, seed + 2);
    let rain = smooth(0.60, 0.80, low);
    let hour = time.rem_euclid(24.0) as f32;
    // Mist comes in the small hours, if they are calm, and the sun lifts it.
    let calm = smooth(0.50, 0.68, noise(time.div_euclid(24.0) as f32 * 1.7 + 0.5 * east, 0.9 * north, 0, seed + 3));
    let dawn = smooth(2.5, 5.0, hour) * (1.0 - smooth(7.0, 9.0, hour));
    let cover = smooth(0.34, 0.62, low);
    Sort { cover, rain, mist: (0.9 * calm * dawn * (1.0 - cover * 0.8)).max(0.22 * rain) }
}

/// Toward the sun (or, for `moon`, a full moon) on the map: x east, y up, z
/// south.
fn heaven(time: f64, (east, north): (f32, f32), moon: bool) -> Vec3 {
    let solar = (time.rem_euclid(24.0)) as f32 - CLOCK + east / 15.0;
    // The moon stands across from the sun, not quite.
    let (hour, high) = if moon { (solar / 24.0 * TAU - 0.25, -DECLINATION) } else { ((solar - 12.0) / 24.0 * TAU, DECLINATION) };
    let (sin, cos) = north.to_radians().sin_cos();
    let up = sin * high.sin() + cos * high.cos() * hour.cos();
    let north = cos * high.sin() - sin * high.cos() * hour.cos();
    Vec3::new(-high.cos() * hour.sin(), up, -north).normalize()
}

impl Weather {
    /// Where nothing changes.
    pub fn still(mood: Mood) -> Self {
        let rain = if mood == Mood::Rain { 1.0 } else { 0.0 };
        let beam = match mood {
            Mood::Afternoon => 0.0,
            Mood::Sunset => 9_000_000.0,
            Mood::Rain => 5_000_000.0,
            // There are floodlights, too.
            Mood::Night => 60_000_000.0,
        };
        let (time, sun) = if mood == Mood::Night { (23.0, Vec3::NEG_Y) } else { (15.0, Vec3::Y) };
        Self { time, cover: rain, rain, mist: 0.0, wet: rain, sun, moon: -sun, drift: Vec2::ZERO, seed: 0, fixed: None, beam: Some(beam) }
    }

    /// A drive begins at that hour. `RACING_WEATHER=rain` (`clear`, `cloudy`,
    /// `overcast`, `storm`, `fog`) keeps it so.
    pub fn begin(hour: f32) -> Self {
        let set = |name: &str| std::env::var(name).ok();
        let hour = set("RACING_HOUR").and_then(|h| h.trim().parse().ok()).unwrap_or(hour);
        let fixed = set("RACING_WEATHER").and_then(|w| Sort::named(&w));
        // Another one each time.
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs() as u32 % 100_000);
        Self { time: hour as f64, seed, fixed, beam: None, wet: f32::NAN, ..Self::still(Mood::Afternoon) }
    }

    /// `dt` seconds later, at that place, whose map lies in the world turned
    /// by `compass`.
    fn turn(&mut self, dt: f32, globe: (f32, f32), compass: Quat) {
        self.time += (dt / HOUR) as f64;
        let to = self.fixed.unwrap_or_else(|| front(self.time, globe, self.seed));
        (self.cover, self.rain, self.mist) = (to.cover, to.rain, to.mist);
        (self.sun, self.moon) = (compass * heaven(self.time, globe, false), compass * heaven(self.time, globe, true));
        self.drift += compass.mul_vec3(Vec3::new(1.0, 0.0, 0.35)).xz() * 0.005 * dt;
        if self.wet.is_nan() {
            self.wet = smooth(0.0, 0.3, self.rain);
        }
        // Wet within half a minute of rain; two or three to dry, sooner in
        // the sun.
        let rate = if self.rain > 0.03 { (0.1 + self.rain) / 28.0 } else { -(1.0 + 1.5 * self.daylight() * (1.0 - self.cover)) / 190.0 };
        self.wet = (self.wet + rate * dt).clamp(0.0, 1.0);
    }

    /// Whether they are the ones that change.
    pub fn lives(&self) -> bool {
        self.beam.is_none()
    }

    pub fn hour(&self) -> f32 {
        self.time.rem_euclid(24.0) as f32
    }

    /// The sun's height, degrees.
    pub fn height(&self) -> f32 {
        self.sun.y.clamp(-1.0, 1.0).asin() * 180.0 / PI
    }

    /// 0 at night, 1 by day.
    pub fn daylight(&self) -> f32 {
        smooth(-7.0, 10.0, self.height())
    }

    /// How much lights are needed: 0 on a fine day to 1.
    pub fn dark(&self) -> f32 {
        if let Some(beam) = self.beam {
            return (beam / 9_000_000.0).min(1.0);
        }
        (1.0 - smooth(-3.0, 8.0, self.height())).max(0.6 * smooth(0.05, 0.4, self.rain)).max(0.7 * smooth(0.15, 0.5, self.mist))
    }

    /// How bright things are that are drawn without the light's help.
    pub fn glare(&self) -> f32 {
        // Under floodlights not so very dark.
        (if self.lives() { 0.05 } else { 0.30 }) + (if self.lives() { 0.95 } else { 0.70 }) * self.daylight()
    }

    /// The player's headlights, lm: by night nothing else lights the road.
    pub fn beam(&self) -> f32 {
        self.beam.unwrap_or_else(|| self.dark() * (80_000_000.0 - 73_000_000.0 * self.daylight()))
    }

    /// How well the road holds.
    pub fn grip(&self) -> f32 {
        1.0 - 0.14 * self.wet
    }

    /// How much slower people drive for it.
    pub fn care(&self) -> f32 {
        1.0 - (0.14 * self.rain).max(0.22 * self.mist)
    }

    /// In words, for the corner of the screen.
    pub fn words(&self) -> String {
        let hour = self.hour();
        let what = match self {
            w if w.rain > 0.65 => "heavy rain",
            w if w.rain > 0.2 => "rain",
            w if w.rain > 0.03 => "drizzle",
            w if w.mist > 0.3 => "fog",
            w if w.cover > 0.85 => "overcast",
            w if w.cover > 0.5 => "cloudy",
            w if w.cover > 0.2 => "some clouds",
            w if w.height() > 0.0 => "sunny",
            _ => "clear night",
        };
        format!("{:02}:{:02}  {what}", hour as u32, (hour.fract() * 60.0) as u32)
    }
}

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>().add_systems(PreUpdate, pass);
    }
}

fn pass(time: Res<Time<Virtual>>, road: Option<Res<Road>>, mood: Res<Mood>, mut weather: ResMut<Weather>, mut game: ResMut<Game>, car: Query<&Position, With<Player>>) {
    let Some(road) = road else {
        if weather.lives() || mood.is_changed() {
            *weather = Weather::still(*mood);
        }
        return;
    };
    // A new road, a new departure.
    if road.is_added() {
        *weather = Weather::begin(game.hour);
    }
    let Some(car) = car.iter().next() else { return };
    let km = road.course(car.0, Vec3::NEG_Z).0 / 1000.0;
    weather.turn(time.delta_secs(), road.way.globe(km), road.way.compass());
    // Kept as it is when one stops, by quarters of an hour.
    if game.left_at > 0.0 && game.left_at == km.floor() {
        let now = (weather.hour() * 4.0).floor() / 4.0;
        if game.left_hour != now {
            game.left_hour = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KASSEL: (f32, f32) = (9.5, 51.3);

    #[test]
    fn the_sun_goes_its_way() {
        let at = |hour: f64| heaven(hour, KASSEL, false);
        let height = |hour: f64| at(hour).y.asin().to_degrees();
        // Kassel, 20 May: sunrise 5:18, noon at 13:18 and 58.8 degrees, sunset 21:14.
        assert!(height(5.1) < 0.0 && height(5.8) > 0.0, "sunrise");
        assert!(height(20.8) > 0.0 && height(21.4) < 0.0, "sunset");
        assert!((height(13.35) - 58.7).abs() < 0.5, "{} at noon", height(13.35));
        assert!(at(7.0).x > 0.7 && at(19.5).x < -0.7 && at(13.35).z > 0.4, "east, west, south");
        assert!(heaven(1.5, KASSEL, true).y > 0.2 && heaven(13.0, KASSEL, true).y < 0.0, "the moon by night");
    }

    /// Over many days: all kinds of weather, none all the time, and nothing
    /// changes from one moment to the next.
    #[test]
    fn it_changes_and_not_all_at_once() {
        const STEPS: usize = 120_000;
        let (mut clear, mut rainy, mut misty, mut before) = (0, 0, 0, front(0.0, KASSEL, 5));
        for i in 1..STEPS {
            // Half a second each.
            let now = front(i as f64 / 240.0, KASSEL, 5);
            assert!((now.cover - before.cover).abs() < 0.02 && (now.rain - before.rain).abs() < 0.02 && (now.mist - before.mist).abs() < 0.02, "a jump: {before:?}, {now:?}");
            assert!(now.rain == 0.0 || now.cover > 0.9, "rain out of a blue sky: {now:?}");
            clear += (now.cover < 0.4) as usize;
            rainy += (now.rain > 0.1) as usize;
            misty += (now.mist > 0.4) as usize;
            before = now;
        }
        let share = |n: usize| n as f32 / STEPS as f32;
        println!("clear {:.2}, rain {:.2}, mist {:.3}", share(clear), share(rainy), share(misty));
        assert!((0.25..0.65).contains(&share(clear)) && (0.08..0.35).contains(&share(rainy)) && (0.005..0.1).contains(&share(misty)));
    }

    /// Within an hour's drive one mostly sees more than one kind.
    #[test]
    fn a_drive_has_some_of_everything() {
        let varied = (0..100u32)
            .filter(|seed| {
                let seen: Vec<Sort> = (0..60).map(|m| front(8.0 + m as f64 * 0.5, (9.5, 54.0 - 0.1 * m as f32), seed * 11)).collect();
                seen.iter().any(|s| s.rain > 0.2) && seen.iter().any(|s| s.cover < 0.4)
            })
            .count();
        assert!(varied > 75, "only {varied} drives of 100 with both sun and rain");
    }

    #[test]
    fn the_road_wets_and_dries() {
        let mut weather = Weather { fixed: Sort::named("rain"), wet: 0.0, beam: None, time: 12.0, ..Weather::still(Mood::Afternoon) };
        let run = |w: &mut Weather, seconds: usize| (0..seconds * 10).for_each(|_| w.turn(0.1, KASSEL, Quat::IDENTITY));
        run(&mut weather, 60);
        assert!(weather.wet > 0.95 && (weather.grip() - 0.86).abs() < 0.01 && weather.dark() > 0.4);
        weather.fixed = Sort::named("clear");
        run(&mut weather, 30);
        assert!(weather.wet > 0.4, "it takes a while");
        run(&mut weather, 200);
        assert!(weather.wet == 0.0 && weather.grip() == 1.0 && weather.dark() < 0.01);
    }
}
