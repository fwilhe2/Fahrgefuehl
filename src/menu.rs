//! The menus: the first page, one for each kind of drive with only what
//! matters for that, the car, the settings, the pause and the results.
//!
//! The rules are the same everywhere, and the same for the keys, the mouse
//! and a gamepad (see [`crate::hand`]): up and down go from row to row, left
//! and right change what the row says, Enter does it, Esc goes back. Where
//! there are a few choices all are in sight, and the mouse takes the one it
//! clicks; where there are many, Enter opens a list ([`crate::picker`]). A
//! drive's page opens on *Start*: who changes nothing presses Enter twice.

use bevy::{ecs::system::SystemParam, prelude::*};

use crate::{
    circuit::clock,
    controls::{Bot, Player},
    game::{Game, Mode, PAINTS, Wanted, livery},
    hand::{Asked, Hand, Make, along, under},
    handling::Style,
    hud::{UI_DIM, UI_PANEL, UI_RED},
    letters,
    loading::Curtain,
    navi::Navi,
    photo::Photo,
    picker::{List, Picker},
    race::{POINTS, Race, Racer, Skill, Standing},
    score,
    settings::{Graphics, Quality},
    sky::Mood,
    sound::{LEVELS, Loudness},
    tempomat::Tempomat,
    tracks::TRACKS,
};

/// Behind much text.
pub const SOLID: Color = Color::srgba(0.03, 0.035, 0.05, 0.90);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Home,
    Drive(Mode),
    Car,
    Settings,
    Controls,
    Credits,
    Pause,
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Open(Page),
    Start,
    Resume,
    Restart,
    Photo,
    ToMenu,
    Back,
    Quit,
    /// In a cup, from the results.
    Next,
    Event,
    Track,
    Rivals,
    Laps,
    Light,
    Handling,
    Paint,
    Graphics,
    Screen,
    Sound,
    Many(List),
}

/// The page that is up by itself, if any; others are opened from it.
fn first(game: &Game) -> Option<Page> {
    match game.mode {
        Mode::Menu => Some(Page::Home),
        _ if game.results => Some(Page::Results),
        _ if game.paused => Some(Page::Pause),
        _ => None,
    }
}

impl Page {
    /// Its rows; in a cup, by its races, from 0.
    fn items(self, mode: Mode, round: Option<usize>) -> &'static [Item] {
        use Item::*;
        match self {
            Page::Home => &[
                Open(Page::Drive(Mode::Race)),
                Open(Page::Drive(Mode::TimeTrial)),
                Open(Page::Drive(Mode::Free)),
                Open(Page::Drive(Mode::Autobahn)),
                Open(Page::Drive(Mode::Stadium)),
                Open(Page::Drive(Mode::Playground)),
                Open(Page::Car),
                Open(Page::Settings),
                Open(Page::Controls),
                Open(Page::Credits),
                Quit,
            ],
            // That goes to all of them.
            Page::Drive(Mode::Race) if round.is_some() => &[Start, Event, Laps, Rivals, Light, Back],
            Page::Drive(Mode::Race) => &[Start, Event, Track, Laps, Rivals, Light, Back],
            Page::Drive(Mode::Autobahn) => &[Start, Many(List::Way), Many(List::From), Many(List::Goal), Many(List::Hour), Back],
            Page::Drive(Mode::Stadium | Mode::Playground) => &[Start, Light, Back],
            Page::Drive(_) => &[Start, Track, Light, Back],
            Page::Car => &[Paint, Handling, Back],
            Page::Settings => &[Graphics, Screen, Sound, Back],
            Page::Controls | Page::Credits => &[Back],
            Page::Pause if mode == Mode::Autobahn => &[Resume, Restart, Many(List::Goal), Many(List::Tempomat), Handling, Photo, Open(Page::Settings), Open(Page::Controls), ToMenu],
            Page::Pause => &[Resume, Restart, Handling, Photo, Open(Page::Settings), Open(Page::Controls), ToMenu],
            Page::Results if mode == Mode::Race && round.is_some_and(|k| k + 1 < TRACKS.len()) => &[Next, ToMenu],
            Page::Results if mode == Mode::Race && round.is_some() => &[ToMenu],
            Page::Results => &[Restart, ToMenu],
        }
    }

    fn name(self) -> &'static str {
        match self {
            Page::Home => "",
            Page::Drive(Mode::Race) => "Race",
            Page::Drive(Mode::TimeTrial) => "Time trial",
            Page::Drive(Mode::Autobahn) => "Autobahn",
            Page::Drive(Mode::Stadium) => "Stadium",
            Page::Drive(Mode::Playground) => "Playground",
            Page::Drive(_) => "Free drive",
            Page::Car => "Car",
            Page::Settings => "Settings",
            Page::Controls => "Controls",
            Page::Credits => "Credits",
            Page::Pause => "Paused",
            Page::Results => "Results",
        }
    }
}

/// All that a menu shows and changes.
#[derive(SystemParam)]
pub struct Things<'w> {
    game: ResMut<'w, Game>,
    race: ResMut<'w, Race>,
    graphics: ResMut<'w, Graphics>,
    mood: ResMut<'w, Mood>,
    loud: ResMut<'w, Loudness>,
    tempomat: ResMut<'w, Tempomat>,
    navi: ResMut<'w, Navi>,
    photo: ResMut<'w, Photo>,
}

/// What a row is like.
enum Kind {
    /// It is done when it is pressed.
    Press,
    /// One of a few, all in sight, and which.
    Few(Vec<String>, usize),
    /// One of many, in a list of its own.
    Many(List),
}

/// Where in `all` it is.
fn which<T: PartialEq>(all: &[T], it: T) -> usize {
    all.iter().position(|a| *a == it).unwrap_or(0)
}

impl Item {
    fn name(self) -> &'static str {
        match self {
            Item::Open(page) => page.name(),
            Item::Start => "Start",
            Item::Resume => "Resume",
            Item::Restart => "Restart",
            Item::Photo => "Photo",
            Item::ToMenu => "Main menu",
            Item::Back => "Back",
            Item::Quit => "Quit",
            Item::Next => "Next race",
            Item::Event => "Event",
            Item::Track => "Track",
            Item::Rivals => "Rivals",
            Item::Laps => "Laps",
            Item::Light => "Light",
            Item::Handling => "Handling",
            Item::Paint => "Paint",
            Item::Graphics => "Graphics",
            Item::Screen => "Screen",
            Item::Sound => "Sound",
            Item::Many(List::Way) => "Way",
            Item::Many(List::From) => "From",
            Item::Many(List::Goal) => "To",
            Item::Many(List::Hour) => "At",
            Item::Many(List::Tempomat) => "Tempomat",
        }
    }

    fn kind(self, t: &Things) -> Kind {
        let few = |all: &[&str], now: usize| Kind::Few(all.iter().map(|s| s.to_string()).collect(), now);
        match self {
            Item::Event => few(&["One race", "Cup"], t.race.cup as usize),
            Item::Track => few(&TRACKS.map(|t| t.name), t.game.track),
            Item::Rivals => few(&["Easy", "Medium", "Hard"], which(&Skill::ALL, t.race.skill)),
            Item::Laps => Kind::Few((1..=9).map(|n| n.to_string()).collect(), t.race.laps as usize - 1),
            Item::Light => few(&["Afternoon", "Sunset", "Rain", "Night"], which(&Mood::ALL, *t.mood)),
            Item::Handling => few(&Style::ALL.map(Style::name), which(&Style::ALL, t.game.style)),
            Item::Paint => few(&PAINTS.map(|p| p.0), t.game.paint),
            Item::Graphics => few(&["Low", "Medium", "High"], which(&Quality::ALL, t.graphics.quality)),
            Item::Screen => few(&["Window", "Full screen"], t.graphics.fullscreen as usize),
            Item::Sound => few(&["Off", LEVELS[0].0, LEVELS[1].0, LEVELS[2].0], if t.loud.off { 0 } else { t.loud.level + 1 }),
            Item::Many(list) => Kind::Many(list),
            _ => Kind::Press,
        }
    }

    /// Takes the `n`-th of a few.
    fn set(self, n: usize, t: &mut Things) {
        match self {
            Item::Event => t.race.cup = n == 1,
            Item::Track => t.game.track = n,
            Item::Rivals => t.race.skill = Skill::ALL[n],
            Item::Laps => t.race.laps = n as u32 + 1,
            Item::Light => *t.mood = Mood::ALL[n],
            Item::Handling => t.game.style = Style::ALL[n],
            Item::Paint => t.game.paint = n,
            Item::Graphics => t.graphics.quality = Quality::ALL[n],
            Item::Screen => t.graphics.fullscreen = n == 1,
            Item::Sound => (t.loud.off, t.loud.level) = (n == 0, if n == 0 { t.loud.level } else { n - 1 }),
            _ => {}
        }
    }

    /// Beside its name on the first page: how it is set, so that one sees
    /// before one goes there.
    fn aside(self, t: &Things) -> String {
        let track = TRACKS[t.game.track].name;
        match self {
            Item::Open(Page::Drive(Mode::Race)) => format!("{}, {} lap{}, {} rivals", if t.race.cup { "the cup" } else { track }, t.race.laps, if t.race.laps == 1 { "" } else { "s" }, format!("{:?}", t.race.skill).to_lowercase()),
            Item::Open(Page::Drive(Mode::TimeTrial)) => format!("{track}, against your best lap"),
            Item::Open(Page::Drive(Mode::Free)) => format!("{track}, nobody else"),
            Item::Open(Page::Drive(Mode::Autobahn)) => {
                let from = t.game.way().stops().get(t.game.from).map_or(format!("on from km {:.0}", t.game.left_at), |s| format!("from {}", s.name));
                format!("{} {from}{}", t.game.way().name, t.navi.goal.as_ref().map_or(String::new(), |to| format!(" to {to}")))
            }
            Item::Open(Page::Drive(Mode::Stadium)) => "football with cars".into(),
            Item::Open(Page::Drive(Mode::Playground)) => "ramps, a loop, and much to knock over".into(),
            Item::Open(Page::Car) => format!("{}, {}", PAINTS[t.game.paint % PAINTS.len()].0, t.game.style.name().to_lowercase()),
            Item::Open(Page::Settings) => "graphics, screen, sound".into(),
            Item::Open(Page::Controls) => "keys and gamepad".into(),
            _ => String::new(),
        }
    }

    /// What there is to say about a row while one is on it.
    fn words(self, page: Page, t: &Things) -> String {
        let track = || {
            let best = score::record(t.game.track, t.game.style).map_or("no lap on record yet".into(), |s| format!("best lap {}", clock(s)));
            format!("{}     {best} ({})", TRACKS[t.game.track].words, t.game.style.name().to_lowercase())
        };
        match self {
            Item::Many(list) => list.words(None, &t.game, &t.navi),
            Item::Start if page == Page::Drive(Mode::Autobahn) => (if t.navi.goal.is_some() { List::Goal } else { List::Way }).words(None, &t.game, &t.navi),
            Item::Event | Item::Start if page == Page::Drive(Mode::Race) && t.race.cup => {
                let best = t.race.cups[which(&Skill::ALL, t.race.skill)];
                let so_far = if best > 0 { format!("best place against these rivals: {}", nth(best)) } else { "points for every place".into() };
                format!("a race on each of the {} tracks     {so_far}", TRACKS.len())
            }
            Item::Event => "one track, and the first over the line wins".into(),
            Item::Start if page.items(Mode::Menu, None).contains(&Item::Track) => track(),
            Item::Track => track(),
            Item::Start | Item::Back | Item::Open(_) => match page {
                Page::Drive(Mode::Stadium) => "two against two, three minutes".into(),
                Page::Drive(Mode::Playground) => "a ski-jump, a loop, a half-pipe, bowling, dominoes".into(),
                _ => String::new(),
            },
            Item::Rivals => "five of them, in the same car as yours".into(),
            Item::Light => match *t.mood {
                Mood::Afternoon | Mood::Sunset => "a dry road",
                Mood::Rain => "the road is wet and holds less",
                Mood::Night => "a dry road, floodlights and a moon",
            }
            .into(),
            Item::Handling => t.game.style.words().into(),
            Item::Paint => PAINTS[t.game.paint % PAINTS.len()].0.into(),
            Item::Graphics => match t.graphics.quality {
                Quality::Low => "for a weak graphics card, or on battery",
                Quality::Medium => "soft shadows, motion blur",
                Quality::High => "shadows further off, a finer blur",
            }
            .into(),
            Item::Screen => "F11 does that anywhere".into(),
            Item::Sound => "M turns it off and on anywhere".into(),
            Item::Restart => "from the beginning".into(),
            Item::Photo => "nothing in the way, and the camera goes where you like".into(),
            _ => String::new(),
        }
    }
}

#[derive(Resource, Default)]
pub struct Menu {
    /// The page that was up by itself last frame.
    first: Option<Page>,
    /// The one opened from it, and from which row.
    then: Option<(Page, usize)>,
    at: usize,
    /// What the mouse points at.
    over: Option<Spot>,
}

/// What the mouse can point at.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Row(usize),
    /// In a row, one of a few.
    One(usize, usize),
    /// The arrows beside one of many.
    Less(usize),
    More(usize),
}

impl Spot {
    fn row(self) -> usize {
        let (Spot::Row(k) | Spot::One(k, _) | Spot::Less(k) | Spot::More(k)) = self;
        k
    }
}

/// Goes through the menu and does what is asked for.
pub fn choose(
    mut asked: ResMut<Asked>,
    mut menu: ResMut<Menu>,
    mut t: Things,
    mut picker: ResMut<Picker>,
    mut wanted: ResMut<Wanted>,
    mut clock: ResMut<Time<Virtual>>,
    mut exit: MessageWriter<AppExit>,
    spots: Query<(&Spot, &ComputedNode, &UiGlobalTransform)>,
    curtain: Query<(), With<Curtain>>,
    (mut commands, players, racers): (Commands, Query<Entity, With<Player>>, Query<(&Racer, Has<Player>)>),
    (windows, bot, mut here): (Query<&Window>, Res<Bot>, Local<bool>),
) {
    // Not through the curtain, nor when one is on the way already.
    if picker.busy || t.photo.on || wanted.0.is_some() || !curtain.is_empty() {
        return;
    }
    let menu = &mut *menu;
    let up = first(&t.game);
    if menu.first != up {
        *menu = Menu { first: up, ..default() };
        asked.let_go();
        if up == Some(Page::Results)
            && t.game.mode == Mode::Race
            && t.race.round() == Some(TRACKS.len() - 1)
            && let Some((me, _)) = racers.iter().find(|r| r.1)
        {
            let place = 1 + racers.iter().filter(|(r, _)| t.race.standing.order(r, me).is_lt()).count();
            t.race.note(place);
        }
        if up == Some(Page::Home) {
            // Where one was last.
            menu.at = which(Page::Home.items(t.game.mode, None), Item::Open(Page::Drive(t.game.last)));
        }
    }
    let looking = windows.iter().any(|w| w.focused);
    if up.is_some() {
        *here = looking;
    }
    let Some(up) = up else {
        // Who goes to another window leaves the car. Who was never there, or
        // went on without looking, has a gamepad; and the bot needs nobody.
        *here |= looking;
        if asked.pause || (*here && !looking && !bot.0) {
            t.game.paused = true;
            clock.pause();
        }
        asked.let_go();
        return;
    };
    let page = menu.then.map_or(up, |t| t.0);
    let list = page.items(t.game.mode, t.race.round());
    let last = list.len() - 1;
    menu.at = menu.at.min(last);
    if asked.step.y != 0 {
        menu.at = along(menu.at, asked.step.y, list.len(), asked.again);
    }
    let over = asked.cursor.and_then(|c| under(c, &spots)).filter(|s| s.row() <= last);
    if asked.moved || asked.click {
        menu.over = over;
        // The mouse picks when it moves, so it doesn't fight the keys.
        menu.at = over.map_or(menu.at, Spot::row);
    }
    if asked.hand != Hand::Mouse {
        menu.over = None;
    }

    let paint = t.game.paint;
    let mut item = list[menu.at];
    let kind = item.kind(&t);
    let (mut go, mut by, mut again) = (asked.go, asked.step.x, asked.again);
    if asked.click {
        match over {
            Some(Spot::One(_, n)) => item.set(n, &mut t),
            Some(Spot::Less(_)) => (by, again) = (-1, false),
            Some(Spot::More(_)) => (by, again) = (1, false),
            // Beside the choices it takes none.
            Some(Spot::Row(_)) => go |= !matches!(kind, Kind::Few(..)),
            None => {}
        }
    }
    match kind {
        // Enter goes to the next one, too.
        Kind::Few(all, now) if by != 0 || go => item.set(along(now, if by != 0 { by } else { 1 }, all.len(), again), &mut t),
        Kind::Many(list) if by != 0 => list.step(by, again, &mut t.game, &mut t.navi, &mut t.tempomat),
        Kind::Many(list) if go => {
            picker.show(list, &t.game, &t.navi, &t.tempomat);
            asked.let_go();
        }
        _ => {}
    }
    if t.game.paint != paint {
        for car in &players {
            commands.entity(car).insert(livery(t.game.paint));
        }
    }

    // Start on the gamepad: off, wherever on the page one is.
    if asked.start {
        match (up, page) {
            (Page::Pause, _) => (item, go) = (Item::Resume, true),
            (_, Page::Drive(_)) => (item, go) = (Item::Start, true),
            _ => go = matches!(item.kind(&t), Kind::Press),
        }
    } else if asked.back {
        (item, go) = match (menu.then, up) {
            (Some(_), _) => (Item::Back, true),
            (None, Page::Pause) => (Item::Resume, true),
            // Nowhere to go back to: to the way out, but not through it.
            _ => {
                menu.at = last;
                return;
            }
        };
    }
    if !go {
        return;
    }
    match item {
        Item::Open(page) => {
            menu.then = Some((page, menu.at));
            menu.at = 0;
            asked.let_go();
        }
        Item::Back => {
            if let Some((_, row)) = menu.then.take() {
                menu.at = row;
                asked.let_go();
            }
        }
        Item::Start => {
            if let Page::Drive(mode) = page {
                t.game.last = mode;
                if mode == Mode::Race && t.race.cup {
                    t.race.standing = Standing::new(t.game.track);
                    t.game.track = 0;
                }
                wanted.0 = Some(mode);
            }
        }
        Item::Resume => {
            t.game.paused = false;
            clock.unpause();
        }
        Item::Restart => wanted.0 = Some(t.game.mode),
        Item::Photo => t.photo.on = true,
        Item::Next => {
            t.race.standing.next(racers.iter().map(|r| r.0));
            t.game.track = t.race.standing.round % TRACKS.len();
            wanted.0 = Some(Mode::Race);
        }
        Item::ToMenu => {
            if t.game.mode == Mode::Race && t.race.cup {
                t.game.track = t.race.standing.home;
            }
            wanted.0 = Some(Mode::Menu);
        }
        Item::Quit => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// What to press, and what that does; for what is in the hand.
pub fn hints(panel: &mut ChildSpawnerCommands, all: &[(String, &str)]) {
    let font = TextFont { font_size: FontSize::Px(14.0), ..default() };
    panel.spawn(Node { align_items: AlignItems::Center, margin: UiRect::axes(px(10.0), px(4.0)), ..default() }).with_children(|row| {
        for (key, does) in all {
            row.spawn((Node { padding: UiRect::axes(px(7.0), px(2.0)), border_radius: BorderRadius::all(px(4.0)), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85))))
                .with_child((Text::new(key.clone()), font.clone(), TextColor(Color::srgb(0.05, 0.06, 0.08))));
            row.spawn((Text::new(*does), font.clone(), TextColor(UI_DIM), Node { margin: UiRect { left: px(7.0), right: px(18.0), ..default() }, ..default() }));
        }
    });
}

/// What does what: on the keys, and on the gamepad there is, or the usual one.
fn controls(make: Make) -> Vec<[String; 3]> {
    let ([a, b, x, y], [lb, rb, lt, rt], [select, start]) = (make.four(), make.shoulders(), make.middle());
    [
        ["Throttle, brake and reverse", "W  S, or arrows", &format!("{rt}  {lt}")],
        ["Steer", "A  D, or arrows", "left stick"],
        ["Look around, nearer, farther", "mouse, wheel", "right stick"],
        ["Look back", "Q", "right stick, press"],
        ["Camera: near, far, hood", "C", select],
        ["Handbrake", "Space", &format!("{a}  or  {rb}")],
        ["Boost: drifts and slipstream fill it", "Shift", &format!("{b}  or  {lb}")],
        ["Back on the road, repaired", "R", y],
        ["Next handling", "H", "D-pad right"],
        ["Pause", "Esc", start],
        ["Autobahn: navigation", "N", x],
        ["Autobahn: flash, let me by", "L", "left stick, press"],
        ["Autobahn: tempomat", "X", "D-pad left"],
        ["… faster, slower", "+  −", "D-pad up, down"],
        ["Stadium, playground: jump, then dash", "F", x],
        ["Stadium: ball camera", "V", "D-pad up"],
        ["Let the bot drive", "B", ""],
        ["Full screen, mute", "F11, M", ""],
        ["Tuning, telemetry", "F1, F2", ""],
    ]
    .map(|row| row.map(str::to_string))
    .to_vec()
}

/// Whose work is in this.
const CREDITS: &str = "The autobahnen, their junctions, limits, cameras, tunnels and bridges, and the cities:\n\
                       © OpenStreetMap contributors, under the Open Database License\n\
                       openstreetmap.org/copyright\n\n\
                       Heights: EU-DEM, produced using Copernicus data and information\n\
                       funded by the European Union\n\n\
                       Borders: Natural Earth (public domain)\n\
                       Letters: Hack\n\
                       Made with Bevy (engine) and Avian (physics)";

#[derive(Component)]
pub struct Root;

/// Draws the menu that is up, afresh whenever something in it changes.
pub fn show(
    mut commands: Commands,
    menu: Res<Menu>,
    t: Things,
    asked: Res<Asked>,
    racers: Query<(&Racer, Has<Player>)>,
    roots: Query<Entity, With<Root>>,
    mut images: ResMut<Assets<Image>>,
    mut title: Local<Option<Handle<Image>>>,
    mut drawn: Local<String>,
) {
    let up = first(&t.game).filter(|up| menu.first == Some(*up) && !t.photo.on);
    let mut standings: Vec<_> = if t.game.results { racers.iter().collect() } else { Vec::new() };
    let cup = t.race.round().filter(|_| t.game.mode == Mode::Race);
    standings.sort_by(|(a, _), (b, _)| if cup.is_some() { t.race.standing.order(a, b) } else { a.place.cmp(&b.place) });
    let mut table: Vec<(String, bool)> = standings
        .iter()
        .enumerate()
        .map(|(k, (r, you))| {
            let points = cup.map_or(String::new(), |_| format!("  {:>4}  {:>5}", format!("+{}", POINTS[r.place.clamp(1, POINTS.len()) - 1]), t.race.standing.points(r)));
            (format!("{}  {:<6}  {:<8}{points}", k + 1, r.name, r.finish.map_or("  -".into(), clock)), *you)
        })
        .collect();
    if cup.is_some() && !table.is_empty() {
        table.insert(0, (format!("{:<11}{:<8}  {:>4}  {:>5}", "", "time", "race", "total"), false));
    }
    let now = up.map_or(String::new(), |up| {
        let g = &t.game;
        let drive = (g.track, g.road, g.from, g.hour, g.style, g.paint, &t.navi.goal);
        format!("{up:?}{:?}{} {:?} {:?}{drive:?}{:?}{}{:?}{:?}{:?}{}{}{table:?}", menu.then, menu.at, menu.over, asked.hand, t.race.skill, t.race.laps, *t.mood, *t.graphics, *t.loud, t.tempomat.on, t.tempomat.kmh)
    });
    if *drawn == now {
        return;
    }
    *drawn = now;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Some(up) = up else { return };
    let page = menu.then.map_or(up, |t| t.0);
    let list = page.items(t.game.mode, t.race.round());
    let at = menu.at.min(list.len() - 1);
    let home = up == Page::Home;
    let title = title.get_or_insert_with(|| images.add(letters::image("FAHRGEFÜHL"))).clone();

    let text = |size: f32, color: Color, words: String| (Text::new(words), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color));
    let round = BorderRadius::all(px(5.0));
    let light = |alpha: f32| Color::srgba(1.0, 1.0, 1.0, alpha);
    let head = match page {
        Page::Results => match standings.iter().find(|(_, you)| *you) {
            // The last race of a cup says how that went.
            Some((you, _)) if cup.is_some_and(|k| k + 1 == TRACKS.len()) => match standings.iter().position(|(_, you)| *you) {
                Some(0) => "You win the cup!".into(),
                k => format!("{} in the cup, {} in this race", nth(k.map_or(you.place, |k| k + 1)), nth(you.place)),
            },
            Some((you, _)) if let Some(k) = cup => format!("Race {} of {}: {}", k + 1, TRACKS.len(), nth(you.place)),
            Some((you, _)) if you.place == 1 => "You win!".into(),
            Some((you, _)) => format!("Finished {}", nth(you.place)),
            None => t.game.headline.clone(),
        },
        _ => page.name().to_string(),
    };
    let wide = match page {
        Page::Controls => 760.0,
        Page::Results => 420.0,
        _ => 640.0,
    };

    commands
        .spawn((
            Root,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                // The first page and all behind it begin at one height.
                justify_content: if home { JustifyContent::Start } else { JustifyContent::Center },
                align_items: if home { AlignItems::Start } else { AlignItems::Center },
                padding: if home { UiRect { left: percent(5), top: px(44.0), ..default() } } else { UiRect::ZERO },
                ..default()
            },
            GlobalZIndex(10),
            BackgroundColor(if home { Color::NONE } else { Color::srgba(0.0, 0.0, 0.0, 0.45) }),
        ))
        .with_children(|root| {
            if home {
                root.spawn((ImageNode::new(title), Node { width: px(560.0), height: px(66.0), margin: UiRect::bottom(px(10.0)), ..default() }));
                root.spawn((Node { width: px(560.0), height: px(5.0), margin: UiRect::bottom(px(18.0)), ..default() }, BackgroundColor(UI_RED)));
            }
            let solid = matches!(page, Page::Controls | Page::Credits);
            root.spawn((
                Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(12.0)), width: px(wide), border_radius: BorderRadius::all(px(8.0)), ..default() },
                BackgroundColor(if solid { SOLID } else { UI_PANEL.with_alpha(0.80) }),
            ))
            .with_children(|panel| {
                if !head.is_empty() {
                    panel.spawn((text(27.0, Color::WHITE, head), Node { margin: UiRect { left: px(12.0), top: px(2.0), bottom: px(8.0), ..default() }, ..default() }));
                }
                for (line, you) in &table {
                    panel
                        .spawn((Node { padding: UiRect::axes(px(12.0), px(3.0)), border_radius: round, ..default() }, BackgroundColor(if *you { light(0.12) } else { Color::NONE })))
                        .with_child(text(19.0, if *you { Color::WHITE } else { UI_DIM }, line.clone()));
                }
                if !table.is_empty() {
                    panel.spawn(Node { height: px(10.0), ..default() });
                }
                if page == Page::Controls {
                    let make = if let Hand::Pad(make) = asked.hand { make } else { Make::default() };
                    let head = ["", "Keys", "Gamepad"].map(str::to_string);
                    for (n, row) in std::iter::once(head).chain(controls(make)).enumerate() {
                        panel.spawn((Node { padding: UiRect::axes(px(12.0), px(1.5)), border_radius: round, ..default() }, BackgroundColor(if n % 2 == 1 { light(0.05) } else { Color::NONE }))).with_children(|line| {
                            for (i, words) in row.into_iter().enumerate() {
                                line.spawn((text(15.0, if i == 0 || n == 0 { UI_DIM.with_alpha(0.7) } else { Color::WHITE }, words), Node { width: px([350.0, 175.0, 190.0][i]), ..default() }));
                            }
                        });
                    }
                }
                if page == Page::Credits {
                    panel.spawn((text(15.0, UI_DIM, CREDITS.into()), Node { margin: UiRect::axes(px(12.0), px(4.0)), ..default() }));
                }
                for (n, item) in list.iter().enumerate() {
                    let on = n == at;
                    let kind = item.kind(&t);
                    // What is done with a press is red all over; elsewhere
                    // red is what has been chosen.
                    let press = matches!(kind, Kind::Press);
                    // Apart from what is above it: the way out, and on the
                    // first page what is no drive.
                    let apart = matches!(item, Item::Back | Item::ToMenu | Item::Quit) || *item == Item::Open(Page::Car);
                    let main = matches!(item, Item::Start | Item::Resume);
                    let back = match (press, on) {
                        (true, true) => UI_RED,
                        (true, false) if main => light(0.10),
                        (false, true) => light(0.09),
                        _ => Color::NONE,
                    };
                    let bright = if on { Color::WHITE } else { UI_DIM };
                    panel
                        .spawn((
                            Spot::Row(n),
                            Node {
                                padding: UiRect::axes(px(12.0), px(if main { 6.0 } else { 3.0 })),
                                margin: UiRect { top: px(if apart { 9.0 } else { 1.0 }), bottom: px(if main { 6.0 } else { 1.0 }), ..default() },
                                min_height: px(33.0),
                                align_items: AlignItems::Center,
                                border_radius: round,
                                ..default()
                            },
                            BackgroundColor(back),
                        ))
                        .with_children(|row| {
                            row.spawn((text(if main { 22.0 } else { 18.0 }, bright, item.name().into()), Node { width: px(if press && page == Page::Home { 150.0 } else { 110.0 }), flex_shrink: 0.0, ..default() }));
                            match kind {
                                Kind::Press => {
                                    row.spawn(text(15.0, if on { Color::WHITE } else { UI_DIM.with_alpha(0.55) }, if home && page == Page::Home { item.aside(&t) } else { String::new() }));
                                }
                                Kind::Few(all, now) => {
                                    row.spawn(Node { flex_wrap: FlexWrap::Wrap, column_gap: px(4.0), row_gap: px(3.0), ..default() }).with_children(|row| {
                                        for (i, words) in all.into_iter().enumerate() {
                                            let spot = Spot::One(n, i);
                                            let over = menu.over == Some(spot);
                                            let (back, color) = match i == now {
                                                true if on => (UI_RED, Color::WHITE),
                                                true => (light(0.24), Color::WHITE),
                                                false if over => (light(0.16), Color::WHITE),
                                                false => (light(0.04), UI_DIM.with_alpha(0.75)),
                                            };
                                            if *item == Item::Paint {
                                                // The colour itself, and a frame round the one chosen.
                                                let (_, [r, g, b], stripes) = PAINTS[i];
                                                let edge = if i == now { if on { UI_RED } else { Color::WHITE } } else if over { light(0.6) } else { light(0.15) };
                                                row.spawn((spot, Node { width: px(52.0), height: px(32.0), border: UiRect::all(px(3.0)), border_radius: round, justify_content: JustifyContent::Center, ..default() }, BorderColor::all(edge), BackgroundColor(Color::srgb(r, g, b)))).with_children(|swatch| {
                                                    if let Some([r, g, b]) = stripes {
                                                        swatch.spawn((Node { width: px(9.0), height: percent(100), ..default() }, BackgroundColor(Color::srgb(r, g, b))));
                                                    }
                                                });
                                                continue;
                                            }
                                            row.spawn((spot, Node { padding: UiRect::axes(px(11.0), px(3.0)), border_radius: round, ..default() }, BackgroundColor(back))).with_child(text(17.0, color, words));
                                        }
                                    });
                                }
                                Kind::Many(list) => {
                                    let arrow = |spot: Spot, sign: &str| {
                                        let over = menu.over == Some(spot);
                                        (
                                            spot,
                                            Node { width: px(34.0), height: px(28.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: round, ..default() },
                                            BackgroundColor(light(if over { 0.30 } else { 0.08 })),
                                            children![text(18.0, if over { Color::WHITE } else { UI_DIM }, sign.into())],
                                        )
                                    };
                                    row.spawn(arrow(Spot::Less(n), "‹"));
                                    let over = menu.over == Some(Spot::Row(n));
                                    let back = if on { UI_RED } else { light(if over { 0.30 } else { 0.10 }) };
                                    row.spawn((
                                        Node { width: px(400.0), height: px(28.0), margin: UiRect::horizontal(px(4.0)), padding: UiRect::horizontal(px(10.0)), justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, border_radius: round, ..default() },
                                        BackgroundColor(back),
                                    ))
                                    .with_children(|value| {
                                        value.spawn(text(17.0, Color::WHITE, list.value(&t.game, &t.navi, &t.tempomat)));
                                        // There is a list behind it.
                                        value.spawn(text(13.0, light(0.7), "▼".into()));
                                    });
                                    row.spawn(arrow(Spot::More(n), "›"));
                                }
                            }
                        });
                }
                panel.spawn((Node { height: px(1.0), margin: UiRect { left: px(12.0), right: px(12.0), top: px(10.0), bottom: px(8.0) }, ..default() }, BackgroundColor(light(0.18))));
                // One line, whether there is something to say or not: nothing
                // moves.
                if !matches!(page, Page::Home | Page::Controls | Page::Credits | Page::Results) {
                    panel.spawn((text(15.0, light(0.9), list[at].words(page, &t)), Node { margin: UiRect::horizontal(px(12.0)), min_height: px(20.0), ..default() }));
                }
                hints(panel, &keys(asked.hand, page, list[at].kind(&t), menu.then.is_some()));
            });
        });
}

/// 1st, 2nd; there are never as many as twenty-one.
fn nth(place: usize) -> String {
    format!("{place}{}", ["th", "st", "nd", "rd"].get(place).unwrap_or(&"th"))
}

/// What to press there.
fn keys(hand: Hand, page: Page, kind: Kind, inside: bool) -> Vec<(String, &'static str)> {
    let list = matches!(kind, Kind::Many(_));
    let changes = !matches!(kind, Kind::Press);
    let back = inside || page == Page::Pause;
    let mut all: Vec<(String, &str)> = Vec::new();
    match hand {
        Hand::Keys => {
            all.push(("↑ ↓".into(), "choose"));
            if changes {
                all.push(("← →".into(), "change"));
            }
            if list || !changes {
                all.push(("Enter".into(), if list { "all of them" } else { "do it" }));
            }
            if back {
                all.push(("Esc".into(), "back"));
            }
        }
        Hand::Mouse => {
            all.push(("Click".into(), if list { "all of them" } else { "take it" }));
            if back {
                all.push(("Right click".into(), "back"));
            }
        }
        Hand::Pad(make) => {
            let ([a, b, ..], [_, start]) = (make.four(), make.middle());
            all.push(("Stick".into(), if changes { "choose, change" } else { "choose" }));
            if list || !changes {
                all.push((a.into(), if list { "all of them" } else { "do it" }));
            }
            if back {
                all.push((b.into(), "back"));
            }
            if matches!(page, Page::Drive(_)) {
                all.push((start.into(), "drive"));
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use bevy::{
        input::{
            keyboard::{Key, KeyboardInput},
            mouse::AccumulatedMouseScroll,
        },
        math::DVec2,
    };

    use super::*;

    const DRIVES: [Mode; 6] = [Mode::Race, Mode::TimeTrial, Mode::Free, Mode::Autobahn, Mode::Stadium, Mode::Playground];

    fn app(mode: Mode) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<AppExit>()
            .add_message::<KeyboardInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<Asked>()
            .init_resource::<Menu>()
            .init_resource::<Race>()
            .init_resource::<Loudness>()
            .init_resource::<Photo>()
            .init_resource::<Graphics>()
            .init_resource::<Tempomat>()
            .init_resource::<Navi>()
            .init_resource::<Picker>()
            .init_resource::<Mood>()
            .init_resource::<Bot>()
            .insert_resource(Wanted(None))
            .insert_resource(Game { mode, last: Mode::Race, hour: 10.0, ..default() })
            .add_systems(PreUpdate, (crate::hand::read, crate::picker::pick).chain())
            .add_systems(Update, choose);
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn(Gamepad::default());
        app.update();
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        app.update();
    }

    fn push(app: &mut App, button: GamepadButton) {
        let mut pads = app.world_mut().query::<&mut Gamepad>();
        pads.single_mut(app.world_mut()).unwrap().digital_mut().press(button);
        app.update();
        let mut pad = pads.single_mut(app.world_mut()).unwrap();
        pad.digital_mut().release(button);
        pad.digital_mut().clear();
        app.update();
    }

    /// Clicks on something, which lies there now.
    fn click(app: &mut App, spot: Spot) {
        let there = app.world_mut().spawn((spot, ComputedNode { size: Vec2::splat(20.0), ..default() }, UiGlobalTransform::from_xy(300.0, 200.0))).id();
        app.world_mut().query::<&mut Window>().single_mut(app.world_mut()).unwrap().set_physical_cursor_position(Some(DVec2::new(301.0, 202.0)));
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        app.update();
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Left);
        mouse.clear();
        app.world_mut().despawn(there);
        app.update();
    }

    fn page(app: &App) -> Page {
        let menu = app.world().resource::<Menu>();
        menu.then.map(|t| t.0).or(menu.first).unwrap()
    }

    fn wanted(app: &App) -> Option<Mode> {
        app.world().resource::<Wanted>().0
    }

    /// The row of an item on the page that is up.
    fn row(app: &App, item: Item) -> usize {
        which(page(app).items(app.world().resource::<Game>().mode, app.world().resource::<Race>().round()), item)
    }

    /// From the start into every kind of drive, with one hand each.
    #[test]
    fn each_hand_alone_can_start_every_drive() {
        for (n, mode) in DRIVES.into_iter().enumerate() {
            let mut keys = app(Mode::Menu);
            for _ in 0..n {
                press(&mut keys, KeyCode::ArrowDown);
            }
            press(&mut keys, KeyCode::Enter);
            assert_eq!((page(&keys), wanted(&keys)), (Page::Drive(mode), None));
            press(&mut keys, KeyCode::Enter);
            assert_eq!(wanted(&keys), Some(mode));

            let mut pad = app(Mode::Menu);
            for _ in 0..n {
                push(&mut pad, GamepadButton::DPadDown);
            }
            push(&mut pad, GamepadButton::South);
            // From any row there.
            push(&mut pad, GamepadButton::DPadDown);
            push(&mut pad, GamepadButton::Start);
            assert_eq!(wanted(&pad), Some(mode));

            let mut mouse = app(Mode::Menu);
            click(&mut mouse, Spot::Row(n));
            click(&mut mouse, Spot::Row(0));
            assert_eq!(wanted(&mouse), Some(mode));
        }
    }

    /// And into every page and back, to the row one came from.
    #[test]
    fn each_hand_alone_gets_back() {
        let hands: [(&str, fn(&mut App, usize), fn(&mut App)); 3] = [
            ("keys", |app, _| press(app, KeyCode::Enter), |app| press(app, KeyCode::Escape)),
            ("pad", |app, _| push(app, GamepadButton::South), |app| push(app, GamepadButton::East)),
            ("mouse", |app, n| click(app, Spot::Row(n)), |app| {
                let back = row(app, Item::Back);
                click(app, Spot::Row(back));
            }),
        ];
        for (hand, enter, back) in hands {
            let mut app = app(Mode::Menu);
            for (n, item) in Page::Home.items(Mode::Menu, None).iter().enumerate() {
                let Item::Open(to) = *item else { continue };
                app.world_mut().resource_mut::<Menu>().at = n;
                enter(&mut app, n);
                assert_eq!(page(&app), to, "{hand}");
                assert!(to.items(Mode::Menu, None).contains(&Item::Back), "a mouse needs something to click");
                back(&mut app);
                assert_eq!((page(&app), app.world().resource::<Menu>().at), (Page::Home, n), "{hand}");
            }
            assert_eq!(wanted(&app), None);
        }
    }

    /// Everything that can be chosen: with the arrows there and back again,
    /// with the gamepad's cross, and by a click right on it.
    #[test]
    fn every_choice_can_be_made() {
        let mut app = app(Mode::Menu);
        fn value(world: &mut World, item: Item) -> String {
            let mut state = bevy::ecs::system::SystemState::<Things>::new(world);
            let t = state.get_mut(world).unwrap();
            match item.kind(&t) {
                Kind::Few(all, now) => all[now].clone(),
                Kind::Many(list) => list.value(&t.game, &t.navi, &t.tempomat),
                Kind::Press => unreachable!(),
            }
        }
        for up in DRIVES.map(Page::Drive).into_iter().chain([Page::Car, Page::Settings]) {
            app.world_mut().resource_mut::<Menu>().then = Some((up, 0));
            for (n, item) in up.items(Mode::Menu, None).iter().enumerate() {
                let few = {
                    let world = app.world_mut();
                    let mut state = bevy::ecs::system::SystemState::<Things>::new(world);
                    match item.kind(&state.get_mut(world).unwrap()) {
                        Kind::Press => continue,
                        Kind::Few(all, _) => all,
                        Kind::Many(_) => Vec::new(),
                    }
                };
                app.world_mut().resource_mut::<Menu>().at = n;
                let before = value(app.world_mut(), *item);
                press(&mut app, KeyCode::ArrowRight);
                assert_ne!(before, value(app.world_mut(), *item), "{item:?}");
                press(&mut app, KeyCode::ArrowLeft);
                assert_eq!(before, value(app.world_mut(), *item), "{item:?}");
                push(&mut app, GamepadButton::DPadRight);
                assert_ne!(before, value(app.world_mut(), *item), "{item:?}");
                for (i, words) in few.iter().enumerate() {
                    click(&mut app, Spot::One(n, i));
                    assert_eq!(*words, value(app.world_mut(), *item));
                }
                if !few.is_empty() {
                    // A cup's page has other rows.
                    click(&mut app, Spot::One(n, 0));
                }
                if few.is_empty() {
                    let before = value(app.world_mut(), *item);
                    click(&mut app, Spot::More(n));
                    assert_ne!(before, value(app.world_mut(), *item), "{item:?}");
                    click(&mut app, Spot::Less(n));
                    assert_eq!(before, value(app.world_mut(), *item), "{item:?}");
                }
            }
        }
    }

    /// The list opens over the menu, and the menu is there again after it.
    #[test]
    fn a_city_is_picked_from_the_list() {
        for pad in [false, true] {
            let mut app = app(Mode::Menu);
            app.world_mut().resource_mut::<Menu>().then = Some((Page::Drive(Mode::Autobahn), 3));
            let at = row(&app, Item::Many(List::Goal));
            app.world_mut().resource_mut::<Menu>().at = at;
            let (enter, leave): (fn(&mut App), fn(&mut App)) =
                if pad { (|app| push(app, GamepadButton::South), |app| push(app, GamepadButton::East)) } else { (|app| press(app, KeyCode::Enter), |app| press(app, KeyCode::Escape)) };
            enter(&mut app);
            assert_eq!(app.world().resource::<Picker>().open, Some(List::Goal));
            leave(&mut app);
            assert!(app.world().resource::<Picker>().open.is_none() && app.world().resource::<Navi>().goal.is_none());
            enter(&mut app);
            if pad { push(&mut app, GamepadButton::DPadDown) } else { press(&mut app, KeyCode::ArrowDown) }
            enter(&mut app);
            assert_eq!(app.world().resource::<Navi>().goal.as_deref(), crate::navi::cities().keys().next().copied());
            assert_eq!((page(&app), app.world().resource::<Menu>().at, wanted(&app)), (Page::Drive(Mode::Autobahn), at, None));
        }
    }

    #[test]
    fn a_drive_is_paused_and_goes_on() {
        let paused = |app: &App| (app.world().resource::<Game>().paused, app.world().resource::<Time<Virtual>>().is_paused());
        let mut app = app(Mode::Race);
        // With the throttle down: that does not run through the menu.
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyW);
        app.update();
        press(&mut app, KeyCode::Escape);
        assert_eq!(paused(&app), (true, true));
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(app.world().resource::<Menu>().at, 0);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyW);
        press(&mut app, KeyCode::Escape);
        assert_eq!(paused(&app), (false, false));
        // B is the boost at the wheel, and goes back in the menu.
        push(&mut app, GamepadButton::East);
        assert_eq!(paused(&app), (false, false));
        push(&mut app, GamepadButton::Start);
        assert_eq!(paused(&app), (true, true));
        push(&mut app, GamepadButton::East);
        assert_eq!(paused(&app), (false, false));
        push(&mut app, GamepadButton::Start);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert_eq!(wanted(&app), Some(Mode::Race), "restart");
    }

    /// Another window comes to the front: the drive waits. It can go on
    /// without the keyboard, and does not stop while the bot drives.
    #[test]
    fn a_drive_waits_for_who_looks_away() {
        let look = |app: &mut App, here: bool| {
            app.world_mut().query::<&mut Window>().single_mut(app.world_mut()).unwrap().focused = here;
            app.update();
        };
        let mut app = app(Mode::Free);
        look(&mut app, false);
        assert!(app.world().resource::<Game>().paused && app.world().resource::<Time<Virtual>>().is_paused());
        app.update();
        push(&mut app, GamepadButton::South);
        app.update();
        assert!(!app.world().resource::<Game>().paused, "with the gamepad it goes on");
        look(&mut app, true);
        assert!(!app.world().resource::<Game>().paused);
        app.world_mut().resource_mut::<Bot>().0 = true;
        look(&mut app, false);
        assert!(!app.world().resource::<Game>().paused, "the bot drives on");
        // From the menu into a drive with another window in front.
        app.world_mut().resource_mut::<Bot>().0 = false;
        app.world_mut().resource_mut::<Game>().mode = Mode::Menu;
        app.update();
        app.world_mut().resource_mut::<Game>().mode = Mode::Free;
        app.update();
        app.update();
        assert!(!app.world().resource::<Game>().paused, "nobody was there to leave");
    }

    /// Through a cup, from the page to the last results; and the circuit that
    /// was chosen before is chosen after it.
    #[test]
    fn a_cup_goes_to_every_track() {
        let mut app = app(Mode::Menu);
        app.world_mut().resource_mut::<Game>().track = 3;
        // Second every time, and nobody else there to add up.
        let me = app.world_mut().query_filtered::<Entity, With<Player>>().iter(app.world()).next();
        let me = me.unwrap_or_else(|| app.world_mut().spawn(Player).id());
        app.world_mut().entity_mut(me).insert(Racer::at(2));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::ArrowDown);
        assert_eq!(app.world().resource::<Menu>().at, row(&app, Item::Event));
        press(&mut app, KeyCode::ArrowRight);
        assert!(!page(&app).items(Mode::Menu, app.world().resource::<Race>().round()).contains(&Item::Track));
        press(&mut app, KeyCode::ArrowUp);
        press(&mut app, KeyCode::Enter);
        for k in 0..TRACKS.len() {
            let world = app.world_mut();
            assert_eq!((world.resource::<Wanted>().0, world.resource::<Game>().track, world.resource::<Race>().round()), (Some(Mode::Race), k, Some(k)));
            world.resource_mut::<Wanted>().0 = None;
            let mut game = world.resource_mut::<Game>();
            (game.mode, game.results) = (Mode::Race, false);
            app.update();
            app.world_mut().resource_mut::<Game>().results = true;
            app.update();
            press(&mut app, KeyCode::Enter);
        }
        assert_eq!((wanted(&app), app.world().resource::<Game>().track), (Some(Mode::Menu), 3));
        let race = app.world_mut().resource_mut::<Race>().into_inner();
        assert_eq!((*race.best(), race.standing.points(&Racer::at(2))), (1, 35), "alone one is first");
        race.note(3);
        race.skill = Skill::Easy;
        race.note(3);
        race.note(4);
        assert_eq!(race.cups, [3, 1, 0], "the best counts, against each strength");
    }

    /// Back where there is nothing to go back to: near the way out, not out.
    #[test]
    fn escape_does_not_quit() {
        let mut app = app(Mode::Menu);
        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<Menu>().at, row(&app, Item::Quit));
        assert!(app.world().resource::<Messages<AppExit>>().is_empty());
        press(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<Messages<AppExit>>().is_empty());
    }
}
