//! What is being played: the menu, a race, a time trial or driving about;
//! the pause; and the words that come up in the middle of the screen.

use bevy::prelude::*;

use crate::{
    autobahn,
    bodywork::Livery,
    circuit::{Circuit, clock},
    controls::{Bot, Controls, Player},
    handling::Style,
    hud::{UI_DIM, UI_PANEL, UI_RED},
    letters,
    level::{self, Level},
    navi::{self, Navi, Picker, Place, cities},
    loading,
    race::{self, Phase, Race, Racer, Skill},
    score::{self, Drifts},
    route::{self, Way},
    settings::{Graphics, Quality},
    sky::Mood,
    sound::Muted,
    tempomat::Tempomat,
    tracks::TRACKS,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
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
    pub paused: bool,
    pub paint: usize,
    /// The circuit chosen, of [`TRACKS`].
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
    /// The keys and the credits are up, over the main menu.
    pub about: bool,
}

impl Game {
    fn way(&self) -> &'static Way {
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
    fn can_go_on(&self) -> bool {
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

fn livery(paint: usize) -> Livery {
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
            .init_resource::<Menu>()
            .add_systems(Startup, first_level)
            .add_systems(Update, (choose, enter, show, race_news, banner).chain());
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
    world.resource_mut::<Menu>().at = 0;
    // The curtain, if it is down, lets time go on when it goes up.
    if world.query_filtered::<(), With<loading::Curtain>>().iter(world).next().is_none() {
        world.resource_mut::<Time<Virtual>>().unpause();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Race,
    TimeTrial,
    Free,
    Track,
    Playground,
    Stadium,
    Autobahn,
    From,
    To,
    Departs,
    Rivals,
    Laps,
    Handling,
    Paint,
    Light,
    Graphics,
    Screen,
    Sound,
    About,
    Back,
    Quit,
    Tempomat,
    Resume,
    Restart,
    ToMenu,
}

const MAIN: &[Item] = &[Item::Race, Item::TimeTrial, Item::Free, Item::Track, Item::Rivals, Item::Laps, Item::Stadium, Item::Playground, Item::Autobahn, Item::From, Item::To, Item::Departs, Item::Handling, Item::Paint, Item::Light, Item::Graphics, Item::Screen, Item::Sound, Item::About, Item::Quit];
const PAUSE: &[Item] = &[Item::Resume, Item::Restart, Item::Handling, Item::Graphics, Item::Sound, Item::ToMenu];
const PAUSE_AUTOBAHN: &[Item] = &[Item::Resume, Item::Restart, Item::To, Item::Tempomat, Item::Handling, Item::Graphics, Item::Sound, Item::ToMenu];
const ABOUT: &[Item] = &[Item::Back];

const KEYS: &str = "W A S D or arrows: drive     Space: handbrake     Shift: boost     C: camera     Q: look back\n\
                    R: back on the road, repaired     Esc: pause     F or pad X: jump     V: ball camera (stadium)\n\
                    Gamepad: triggers, left stick, A handbrake, B boost, Y back on the road, Start pause\n\
                    Drifting and slipstreaming fill the boost.     H or pad right: next handling\n\
                    Autobahn: N or press the left stick: navigation     X or pad left: tempomat     + and - or pad up and down: its speed\n\
                    F1 tuning  F2 telemetry  B bot drives  T proving ground (Heimring)";

/// Whose work is in this.
const CREDITS: &str = "The autobahnen, their junctions, limits, cameras, tunnels and bridges, and the cities:\n\
                       © OpenStreetMap contributors, under the Open Database License (openstreetmap.org/copyright)\n\
                       Heights: EU-DEM, produced using Copernicus data and information funded by the European Union\n\
                       Borders: Natural Earth (public domain)     Letters: Hack\n\
                       Made with Bevy (engine) and Avian (physics)";
const RESULTS: &[Item] = &[Item::Restart, Item::ToMenu];

/// The menu that is up, if any.
fn items(game: &Game) -> &'static [Item] {
    if game.mode == Mode::Menu {
        if game.about { ABOUT } else { MAIN }
    } else if game.results {
        RESULTS
    } else if game.paused {
        if game.mode == Mode::Autobahn { PAUSE_AUTOBAHN } else { PAUSE }
    } else {
        &[]
    }
}

impl Item {
    fn label(self, game: &Game, race: &Race, graphics: &Graphics, mood: Mood, muted: bool, tempomat: &Tempomat, navi: &Navi) -> String {
        match self {
            Item::Race => "Race".into(),
            Item::TimeTrial => "Time trial".into(),
            Item::Free => "Free drive".into(),
            Item::Track => format!("Track     < {} >", TRACKS[game.track].name),
            Item::Playground => "Playground".into(),
            Item::Stadium => "Stadium: car football".into(),
            Item::Autobahn => {
                let (from, to) = game.way().ends();
                format!("Autobahn  < {}  {from} – {to} >", game.way().name)
            }
            Item::From => match game.way().stops().get(game.from) {
                Some(city) => format!("  from    < {} >", city.name),
                None => format!("  from    < on from km {:.0} >", game.left_at),
            },
            Item::To => format!("  to      < {} >", navi.goal.as_deref().unwrap_or("nowhere, just drive")),
            Item::About => "Keys and credits".into(),
            Item::Back => "Back".into(),
            Item::Departs => format!("  at      < {:02}:{:02} >", game.hour as u32, (game.hour.fract() * 60.0) as u32),
            Item::Rivals => format!("Rivals    < {:?} >", race.skill),
            Item::Laps => format!("Laps      < {} >", race.laps),
            Item::Handling => format!("Handling  < {} >", game.style.name()),
            Item::Paint => format!("Paint     < {} >", PAINTS[game.paint].0),
            Item::Light => format!("Light     < {mood:?} >"),
            Item::Graphics => format!("Graphics  < {:?} >", graphics.quality),
            Item::Screen => format!("Screen    < {} >", if graphics.fullscreen { "full" } else { "window" }),
            Item::Sound => format!("Sound     < {} >", if muted { "off" } else { "on" }),
            Item::Tempomat => format!("Tempomat  < {} >", if tempomat.on { format!("{} km/h", tempomat.kmh) } else { "off".into() }),
            Item::Quit => "Quit".into(),
            Item::Resume => "Resume".into(),
            Item::Restart => "Restart".into(),
            Item::ToMenu => "Main menu".into(),
        }
    }
}

#[derive(Resource, Default)]
struct Menu {
    at: usize,
}

#[derive(Component)]
struct MenuRoot;

#[derive(Component)]
struct Row(usize);

/// Moves through the menu and does what is picked.
fn choose(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    rows: Query<(&Row, &ComputedNode, &UiGlobalTransform)>,
    window: Single<&Window>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pointer: Local<Option<Vec2>>,
    mut menu: ResMut<Menu>,
    mut game: ResMut<Game>,
    mut race: ResMut<Race>,
    mut wanted: ResMut<Wanted>,
    mut muted: ResMut<Muted>,
    (mut graphics, mut mood, mut tempomat, mut navi, mut picker): (ResMut<Graphics>, ResMut<Mood>, ResMut<Tempomat>, ResMut<Navi>, ResMut<Picker>),
    mut clock: ResMut<Time<Virtual>>,
    mut exit: MessageWriter<AppExit>,
    (mut commands, player): (Commands, Query<Entity, With<Player>>),
    mut stick: Local<bool>,
) {
    if picker.busy {
        return;
    }
    let pad = |b: GamepadButton| pads.iter().any(|p| p.just_pressed(b));
    let key = |list: &[KeyCode]| list.iter().any(|k| keys.just_pressed(*k));
    if key(&[KeyCode::Escape]) || pad(GamepadButton::Start) {
        game.about = false;
        if game.mode != Mode::Menu && !game.results {
            game.paused = !game.paused;
            menu.at = 0;
            if game.paused { clock.pause() } else { clock.unpause() }
        }
        return;
    }
    let list = items(&game);
    if list.is_empty() {
        return;
    }
    // The stick counts once each time it leaves the middle.
    let tilt = pads.iter().next().map_or(0.0, |p| p.get(GamepadAxis::LeftStickY).unwrap_or(0.0));
    let flicked = tilt.abs() > 0.6 && !*stick;
    *stick = tilt.abs() > 0.4;
    let n = list.len();
    if key(&[KeyCode::ArrowDown, KeyCode::KeyS]) || pad(GamepadButton::DPadDown) || (flicked && tilt < 0.0) {
        menu.at = (menu.at + 1) % n;
    }
    if key(&[KeyCode::ArrowUp, KeyCode::KeyW]) || pad(GamepadButton::DPadUp) || (flicked && tilt > 0.0) {
        menu.at = (menu.at + n - 1) % n;
    }
    menu.at = menu.at.min(n - 1);
    let left = key(&[KeyCode::ArrowLeft, KeyCode::KeyA]) || pad(GamepadButton::DPadLeft);
    let right = key(&[KeyCode::ArrowRight, KeyCode::KeyD]) || pad(GamepadButton::DPadRight);
    let mut go = key(&[KeyCode::Enter, KeyCode::Space]) || pad(GamepadButton::South);
    // The mouse picks when it moves, so it doesn't fight the keys.
    let cursor = window.physical_cursor_position();
    let moved = cursor != *pointer;
    *pointer = cursor;
    let clicked = mouse.just_pressed(MouseButton::Left);
    if let Some(cursor) = cursor
        && (moved || clicked)
        && let Some((row, ..)) = rows.iter().find(|(_, node, transform)| node.contains_point(**transform, cursor))
    {
        menu.at = row.0.min(n - 1);
        go |= clicked;
    }
    let step = right as i32 - left as i32 + (go && !(left || right)) as i32;
    match list[menu.at] {
        Item::Rivals if step != 0 => {
            let k = Skill::ALL.iter().position(|s| *s == race.skill).unwrap_or(1) as i32;
            race.skill = Skill::ALL[(k + step).rem_euclid(3) as usize];
        }
        Item::Track if step != 0 => game.track = (game.track as i32 + step).rem_euclid(TRACKS.len() as i32) as usize,
        Item::Autobahn if left || right => {
            game.road = (game.road as i32 + step).rem_euclid(route::ways().len() as i32) as usize;
            game.from = if game.can_go_on() { game.way().stops().len() } else { 0 };
        }
        Item::From if step != 0 => {
            // The last choice only after a drive.
            let n = game.way().stops().len() as i32 + game.can_go_on() as i32;
            game.from = (game.from as i32 + step).rem_euclid(n) as usize;
        }
        Item::To if left || right => {
            // Through all there are, and nowhere.
            let all: Vec<Option<&str>> = std::iter::once(None).chain(cities().keys().map(|c| Some(*c))).collect();
            let k = all.iter().position(|c| *c == navi.goal.as_deref()).unwrap_or(0) as i32;
            navi.go(all[(k + step).rem_euclid(all.len() as i32) as usize].map(str::to_string));
        }
        Item::To if go => {
            // There the list is over the road; the menu goes.
            if game.mode == Mode::Autobahn {
                game.paused = false;
            }
            picker.show(navi.goal.as_deref());
        }
        // On the hour, wherever one stopped in between.
        Item::Departs if step != 0 => game.hour = (if step > 0 { game.hour.floor() + 1.0 } else { game.hour.ceil() - 1.0 }).rem_euclid(24.0),
        Item::Laps if step != 0 => race.laps = (race.laps as i32 - 1 + step).rem_euclid(9) as u32 + 1,
        Item::Handling if step != 0 => game.style = game.style.step(step),
        // Enter turns it on and off.
        Item::Tempomat if left || right => tempomat.step(step),
        Item::Tempomat if go => tempomat.toggle(),
        Item::Paint if step != 0 => {
            game.paint = (game.paint as i32 + step).rem_euclid(PAINTS.len() as i32) as usize;
            for car in &player {
                commands.entity(car).insert(livery(game.paint));
            }
        }
        Item::Light if step != 0 => {
            let k = Mood::ALL.iter().position(|m| *m == *mood).unwrap_or(0) as i32;
            *mood = Mood::ALL[(k + step).rem_euclid(3) as usize];
        }
        Item::Graphics if step != 0 => {
            let k = Quality::ALL.iter().position(|q| *q == graphics.quality).unwrap_or(2) as i32;
            graphics.quality = Quality::ALL[(k + step).rem_euclid(3) as usize];
        }
        Item::Screen if step != 0 => graphics.fullscreen = !graphics.fullscreen,
        Item::Sound if step != 0 => muted.0 = !muted.0,
        item if go => match item {
            Item::Race => wanted.0 = Some(Mode::Race),
            Item::TimeTrial => wanted.0 = Some(Mode::TimeTrial),
            Item::Free => wanted.0 = Some(Mode::Free),
            Item::Playground => wanted.0 = Some(Mode::Playground),
            Item::Stadium => wanted.0 = Some(Mode::Stadium),
            Item::Autobahn => wanted.0 = Some(Mode::Autobahn),
            Item::About => {
                game.about = true;
                menu.at = 0;
            }
            Item::Back => {
                game.about = false;
                menu.at = MAIN.iter().position(|i| *i == Item::About).unwrap_or(0);
            }
            Item::Resume => {
                game.paused = false;
                clock.unpause();
            }
            Item::Restart => wanted.0 = Some(game.mode),
            Item::ToMenu => wanted.0 = Some(Mode::Menu),
            Item::Quit => {
                exit.write(AppExit::Success);
            }
            _ => {}
        },
        _ => {}
    }
}

/// Draws the menu that is up, afresh whenever something in it changes.
fn show(
    mut commands: Commands,
    menu: Res<Menu>,
    game: Res<Game>,
    race: Res<Race>,
    muted: Res<Muted>,
    (graphics, mood, tempomat, navi): (Res<Graphics>, Res<Mood>, Res<Tempomat>, Res<Navi>),
    racers: Query<(&Racer, Has<Player>)>,
    roots: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut title: Local<Option<Handle<Image>>>,
    mut drawn: Local<String>,
) {
    let list = items(&game);
    let labels: Vec<String> = list.iter().map(|i| i.label(&game, &race, &graphics, *mood, muted.0, &tempomat, &navi)).collect();
    let mut standings: Vec<_> = if game.results { racers.iter().collect() } else { Vec::new() };
    standings.sort_by_key(|(r, _)| r.place);
    let table: Vec<(String, bool)> = standings
        .iter()
        .map(|(r, you)| (format!("{}  {:<6}  {}", r.place, r.name, r.finish.map_or("  -".into(), clock)), *you))
        .collect();
    let now = format!("{labels:?}{}{table:?}", menu.at);
    if *drawn == now {
        return;
    }
    *drawn = now;
    for root in &roots {
        commands.entity(root).despawn();
    }
    if list.is_empty() {
        return;
    }
    let main = game.mode == Mode::Menu;
    let title = title.get_or_insert_with(|| images.add(letters::image("FAHRGEFÜHL"))).clone();
    let text = |size: f32, color: Color, words: String| (Text::new(words), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color));
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: if main { AlignItems::Start } else { AlignItems::Center },
                padding: UiRect::left(if main { percent(7) } else { px(0) }),
                ..default()
            },
            GlobalZIndex(10),
            BackgroundColor(if main { Color::NONE } else { Color::srgba(0.0, 0.0, 0.0, 0.45) }),
        ))
        .with_children(|root| {
            if main {
                root.spawn((ImageNode::new(title), Node { width: px(560), height: px(66), margin: UiRect::bottom(px(10)), ..default() }));
                root.spawn((Node { width: px(560), height: px(5), margin: UiRect::bottom(px(18)), ..default() }, BackgroundColor(UI_RED)));
            }
            root.spawn((
                Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(10)), min_width: px(380), border_radius: BorderRadius::all(px(8)), ..default() },
                BackgroundColor(UI_PANEL),
            ))
            .with_children(|panel| {
                if !main {
                    let head = if let Some((you, _)) = standings.iter().find(|(_, you)| *you) {
                        match you.place {
                            1 => "You win!".into(),
                            place => format!("Finished {place}{}", ["", "st", "nd", "rd"].get(place).unwrap_or(&"th")),
                        }
                    } else if game.results {
                        game.headline.clone()
                    } else {
                        "Paused".to_string()
                    };
                    panel.spawn((text(30.0, Color::WHITE, head), Node { margin: UiRect::all(px(8)), ..default() }));
                }
                for (line, you) in table {
                    panel.spawn((
                        Node { padding: UiRect::axes(px(12), px(3)), border_radius: BorderRadius::all(px(4)), ..default() },
                        BackgroundColor(if you { Color::srgba(1.0, 1.0, 1.0, 0.12) } else { Color::NONE }),
                    ))
                    .with_child(text(19.0, if you { Color::WHITE } else { UI_DIM }, line));
                }
                if game.results {
                    panel.spawn(Node { height: px(10), ..default() });
                }
                for (k, label) in labels.into_iter().enumerate() {
                    let on = k == menu.at;
                    panel
                        .spawn((
                            Row(k),
                            Node { padding: UiRect::axes(px(14), px(1)), border_radius: BorderRadius::all(px(5)), ..default() },
                            BackgroundColor(if on { UI_RED } else { Color::NONE }),
                        ))
                        .with_child(text(18.0, if on { Color::WHITE } else { UI_DIM }, label));
                }
            });
            if main && !game.about {
                let best = score::record(game.track, game.style).map_or("no lap on record on this track yet".into(), |t| format!("best lap on this track {}", clock(t)));
                let best = match list[menu.at.min(list.len() - 1)] {
                    Item::Handling => game.style.words().into(),
                    Item::Autobahn | Item::From => format!("{:.0} km, past {} cities", game.way().length() * route::SCALE, game.way().stops().len()),
                    Item::Departs => "a day lasts 48 minutes, and the weather comes as it comes".into(),
                    Item::Light => "on the circuits, the playground and in the stadium".into(),
                    Item::To => navi.goal.as_ref().and_then(|goal| {
                        let from = game.departure();
                        let route = navi::find(Place { side: navi::better(from, goal)?, ..from }, goal)?;
                        Some(format!("{:.0} km, {}     Enter: the list", navi::real(route.far), route.via().join(" > ")))
                    }).unwrap_or("Enter: the list of cities. The navigation leads there.".into()),
                    _ => best,
                };
                root.spawn((text(15.0, Color::srgba(1.0, 1.0, 1.0, 0.85), best), Node { margin: UiRect::top(px(14)), ..default() }));
            }
            let help = if game.about { format!("{KEYS}\n\n{CREDITS}") } else if main { "Arrows and Enter, or the mouse".into() } else { KEYS.to_string() };
            let (size, bright, pad, back) = if game.about { (15.0, 0.95, 14, Color::srgba(0.02, 0.025, 0.04, 0.86)) } else { (13.0, 0.75, 0, Color::NONE) };
            root.spawn((
                text(size, Color::srgba(1.0, 1.0, 1.0, bright), help),
                TextLayout::justify(if main { Justify::Left } else { Justify::Center }),
                Node { margin: UiRect::top(px(if main { 10 } else { 22 })), padding: UiRect::all(px(pad)), border_radius: BorderRadius::all(px(8)), ..default() },
                BackgroundColor(back),
            ));
        });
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
pub fn hands_off(game: Res<Game>, race: Res<Race>, mut controls: ResMut<Controls>, mut bot: ResMut<Bot>, mut took: Local<bool>) {
    if game.mode == Mode::Menu || game.paused {
        *controls = Controls { gamepad: controls.gamepad, ..default() };
    }
    // Over the line, the bot brings the car home.
    let home = game.mode == Mode::Race && race.phase == Phase::Finished;
    if home != *took {
        *took = home;
        bot.0 = home;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(mode: Mode) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<AppExit>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Menu>()
            .init_resource::<Race>()
            .init_resource::<Muted>()
            .init_resource::<Graphics>()
            .init_resource::<Tempomat>()
            .init_resource::<Navi>()
            .init_resource::<Picker>()
            .init_resource::<Mood>()
            .insert_resource(Wanted(None))
            .insert_resource(Game { mode, hour: 10.0, ..default() })
            .add_systems(Update, choose);
        app.world_mut().spawn(Window::default());
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    #[test]
    fn the_menu_picks_what_it_says() {
        for (downs, mode) in [(0, Mode::Race), (1, Mode::TimeTrial), (2, Mode::Free), (6, Mode::Stadium), (7, Mode::Playground), (8, Mode::Autobahn)] {
            let mut app = app(Mode::Menu);
            for _ in 0..downs {
                press(&mut app, KeyCode::ArrowDown);
            }
            press(&mut app, KeyCode::Enter);
            assert_eq!(app.world().resource::<Wanted>().0, Some(mode));
        }
    }

    #[test]
    fn choices_change_and_come_round() {
        let mut app = app(Mode::Menu);
        for item in [Item::Track, Item::Rivals, Item::Laps, Item::Handling, Item::Paint, Item::Light, Item::Graphics, Item::Screen, Item::Sound, Item::Autobahn, Item::From, Item::To, Item::Departs] {
            let at = MAIN.iter().position(|i| *i == item).unwrap();
            app.world_mut().resource_mut::<Menu>().at = at;
            let label = |app: &App| {
                let w = app.world();
                item.label(w.resource::<Game>(), w.resource::<Race>(), w.resource::<Graphics>(), *w.resource::<Mood>(), w.resource::<Muted>().0, w.resource::<Tempomat>(), w.resource::<Navi>())
            };
            let before = label(&app);
            press(&mut app, KeyCode::ArrowRight);
            assert_ne!(before, label(&app));
            press(&mut app, KeyCode::ArrowLeft);
            assert_eq!(before, label(&app));
        }
    }

    #[test]
    fn escape_pauses_and_resumes() {
        let mut app = app(Mode::Race);
        press(&mut app, KeyCode::Escape);
        assert!(app.world().resource::<Game>().paused && app.world().resource::<Time<Virtual>>().is_paused());
        press(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<Game>().paused && !app.world().resource::<Time<Virtual>>().is_paused());
        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<Wanted>().0, Some(Mode::Race), "restart");
    }
}
