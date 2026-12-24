//! What is being played: a race, a time trial or driving about, and going
//! from one to the other; and the words that come up in the middle of the
//! screen. Where one chooses is in [`crate::menu`].

use bevy::prelude::*;

use crate::{
    autobahn,
    bodywork::Livery,
    circuit::Circuit,
    controls::{Bot, Controls, Player},
    handling::Style,
    level::{self, Level},
    loading, menu,
    navi::Place,
    picker::Picker,
    race::{self, Phase, Race, Racer},
    route::{self, Way},
    score::Drifts,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Mode {
    Menu,
    Race,
    TimeTrial,
    #[default]
    Free,
    Playground,
    Stadium,
    Autobahn,
}

impl Mode {
    /// Where it is played; the menu stays wherever one was.
    fn level(self, track: usize, now: Option<Level>) -> Level {
        match self {
            Mode::Menu => now.unwrap_or(Level::Track(track)),
            Mode::Race | Mode::TimeTrial | Mode::Free => Level::Track(track),
            Mode::Playground => Level::Playground,
            Mode::Stadium => Level::Stadium,
            Mode::Autobahn => Level::Autobahn,
        }
    }
}

#[derive(Resource, Default)]
pub struct Game {
    pub mode: Mode,
    /// What was driven last: the menu begins there.
    pub last: Mode,
    pub paused: bool,
    pub paint: usize,
    /// The circuit chosen, of [`crate::tracks::TRACKS`].
    pub track: usize,
    /// The autobahn chosen, of [`route::ways`].
    pub road: usize,
    /// Where a drive down it starts: one of the cities, or, after the last,
    /// where one stopped.
    pub from: usize,
    /// When it starts, h.
    pub hour: f32,
    /// Where one stopped, km from the beginning of the way with that key, and
    /// what time it was.
    pub left_at: f64,
    pub left_on: String,
    pub left_hour: f32,
    /// How the car handles.
    pub style: Style,
    /// Over the results, where they are not a race's.
    pub headline: String,
    /// The race's result is up.
    pub results: bool,
}

impl Game {
    pub fn way(&self) -> &'static Way {
        &route::ways()[self.road]
    }

    /// Where on the autobahn to start, km from its beginning.
    pub fn autobahn_from(&self) -> f64 {
        self.way().stops().get(self.from).map_or(self.left_at, |s| s.km)
    }

    /// The same for the navigation.
    pub fn departure(&self) -> Place {
        Place { way: self.road, side: 1.0, t: self.way().at(self.autobahn_from() * 1000.0) }
    }

    /// Whether one stopped on the way chosen, and can go on.
    pub fn can_go_on(&self) -> bool {
        self.left_at > 0.0 && self.left_on == self.way().key
    }
}

/// A few words for a moment, in the middle.
#[derive(Resource, Default)]
pub struct Banner {
    pub text: String,
    pub color: Color,
    pub left: f32,
}

impl Banner {
    pub fn say(&mut self, text: impl Into<String>, color: Color, seconds: f32) {
        (self.text, self.color, self.left) = (text.into(), color, seconds);
    }
}

pub const PAINTS: [(&str, [f32; 3], Option<[f32; 3]>); 7] = [
    ("Signal red", [0.60, 0.012, 0.018], None),
    ("Night blue", [0.015, 0.06, 0.22], Some([0.9, 0.9, 0.88])),
    ("Papaya", [0.95, 0.30, 0.01], None),
    ("Silver", [0.62, 0.64, 0.66], None),
    ("Moss", [0.06, 0.20, 0.10], Some([0.93, 0.70, 0.10])),
    ("White", [0.88, 0.88, 0.86], Some([0.62, 0.02, 0.02])),
    ("Anthracite", [0.05, 0.055, 0.065], Some([0.95, 0.32, 0.02])),
];

pub fn livery(paint: usize) -> Livery {
    let (_, [r, g, b], stripes) = PAINTS[paint % PAINTS.len()];
    Livery { paint: Color::srgb(r, g, b), stripes: stripes.map(|[r, g, b]| Color::srgb(r, g, b)), ghost: false }
}

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        let set = |name: &str| std::env::var_os(name).is_some();
        // Scripted runs go straight to driving; `RACING_MODE` says what.
        let scripted = ["RACING_DRIVE", "RACING_REPLAY", "RACING_SCREENSHOT", "RACING_TOUR", "RACING_START", "RACING_LEVEL"].into_iter().any(set);
        let level = std::env::var("RACING_LEVEL").ok().and_then(|l| Level::named(&l));
        let first = match std::env::var("RACING_MODE").as_deref() {
            Ok("menu") => Mode::Menu,
            Ok("race") => Mode::Race,
            Ok("trial") => Mode::TimeTrial,
            Ok("free") => Mode::Free,
            _ if level == Some(Level::Playground) => Mode::Playground,
            _ if level == Some(Level::Stadium) => Mode::Stadium,
            _ if level == Some(Level::Autobahn) => Mode::Autobahn,
            _ if scripted => Mode::Free,
            _ => Mode::Menu,
        };
        app.insert_resource(Game { hour: 10.0, ..default() })
            .insert_resource(Wanted(Some(first)))
            .init_resource::<Banner>()
            .init_resource::<menu::Menu>()
            .add_systems(Startup, first_level)
            .add_systems(Update, (menu::choose, enter, menu::show, race_news, banner).chain());
    }
}

/// A mode to go to, next frame.
#[derive(Resource)]
pub struct Wanted(pub Option<Mode>);

/// The first place, behind the curtain that is down already.
fn first_level(world: &mut World) {
    let mode = world.resource::<Wanted>().0.unwrap_or_default();
    let level = mode.level(world.resource::<Game>().track, None);
    level::load(world, level, false);
}

fn enter(world: &mut World, mut frames: Local<u32>, mut been: Local<bool>) {
    let Some(mode) = world.resource::<Wanted>().0 else { return };
    let now = world.get_resource::<Level>().copied();
    let level = mode.level(world.resource::<Game>().track, now);
    // A track is the same every time; elsewhere things get knocked about.
    let anew = *been && !level.is_track() && mode != Mode::Menu;
    if now != Some(level) || anew {
        // The curtain first, on screen, then the work behind it.
        *frames += 1;
        if *frames == 1 {
            let _ = world.run_system_cached(loading::hang);
        }
        if *frames < 3 {
            return;
        }
        *frames = 0;
        race::stop(world);
        level::load(world, level, true);
    }
    *been = true;
    world.resource_mut::<Wanted>().0 = None;
    let Ok(player) = world.query_filtered::<Entity, With<Player>>().single(world) else {
        world.resource_mut::<Wanted>().0 = Some(mode);
        return;
    };
    let scripted = std::env::var_os("RACING_START").is_some() || std::env::var_os("RACING_REPLAY").is_some();
    let first = !world.entity(player).contains::<Livery>();
    let paint = world.resource::<Game>().paint;
    if first {
        world.entity_mut(player).insert(livery(paint));
    }
    race::stop(world);
    let pose = {
        let circuit = world.get_resource::<Circuit>();
        match circuit {
            Some(circuit) if mode == Mode::Menu => circuit.along(-13.0),
            // Wherever along it one was.
            None if mode == Mode::Menu && level == Level::Autobahn => autobahn::lay_by(world, player),
            _ if level == Level::Autobahn => autobahn::start(world),
            _ => level.start(circuit),
        }
    };
    if !(first && scripted) {
        race::place(world, player, pose);
    }
    match mode {
        Mode::Race => race::start(world),
        Mode::Menu => world.resource_mut::<Bot>().0 = false,
        _ => {}
    }
    *world.resource_mut::<Drifts>() = Drifts::default();
    let mut game = world.resource_mut::<Game>();
    if game.mode == Mode::Autobahn && mode == Mode::Menu && game.left_at > 0.0 {
        // Next time from here.
        game.road = route::named(&game.left_on);
        game.from = game.way().stops().len();
        game.hour = game.left_hour;
    }
    game.mode = mode;
    game.paused = false;
    game.results = false;
    // The curtain, if it is down, lets time go on when it goes up.
    if world.query_filtered::<(), With<loading::Curtain>>().iter(world).next().is_none() {
        world.resource_mut::<Time<Virtual>>().unpause();
    }
}

/// Countdown, final lap, the finish.
fn race_news(race: Res<Race>, mut game: ResMut<Game>, mut banner: ResMut<Banner>, me: Query<&Racer, With<Player>>, circuit: Option<Res<Circuit>>, mut before: Local<(u32, bool)>) {
    if game.mode != Mode::Race {
        *before = (0, false);
        return;
    }
    let (Ok(me), Some(circuit)) = (me.single(), circuit) else { return };
    match race.phase {
        Phase::Countdown(_) => *before = (0, false),
        Phase::Racing => {
            if !before.1 {
                before.1 = true;
                banner.say("GO!", Color::srgb(0.45, 1.0, 0.5), 1.0);
            }
            let lap = (me.progress / circuit.length).max(0.0) as u32;
            if lap > before.0 {
                before.0 = lap;
                if lap + 1 == race.laps {
                    banner.say("FINAL LAP", Color::srgb(1.0, 0.85, 0.3), 2.0);
                }
            }
        }
        Phase::Finished => {
            if before.0 != u32::MAX {
                before.0 = u32::MAX;
                banner.say("FINISH", Color::WHITE, 2.0);
            }
            if banner.left <= 0.0 {
                game.results = true;
            }
        }
        Phase::Off => {}
    }
}

fn banner(time: Res<Time>, mut banner: ResMut<Banner>) {
    if banner.left > 0.0 {
        banner.left -= time.delta_secs();
    }
}

/// While a menu is up, or the race is run, the car isn't the player's.
pub fn hands_off(game: Res<Game>, race: Res<Race>, picker: Res<Picker>, mut controls: ResMut<Controls>, mut bot: ResMut<Bot>, mut took: Local<bool>) {
    if game.mode == Mode::Menu || game.paused || picker.busy {
        *controls = Controls { gamepad: controls.gamepad, ..default() };
    }
    // The car behind the menu stays parked, whatever key is pressed.
    if game.mode == Mode::Menu && bot.0 {
        bot.0 = false;
    }
    // Over the line, the bot brings the car home.
    let home = game.mode == Mode::Race && race.phase == Phase::Finished;
    if home != *took {
        *took = home;
        bot.0 = home;
    }
}
