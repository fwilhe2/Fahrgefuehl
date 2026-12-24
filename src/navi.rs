//! The navigation: from where one is to a city, over all the autobahnen.
//!
//! One only ever leaves a way by an exit, and each leads to one place of
//! another (see `junction`): so the exits are what the way is searched
//! through, by Dijkstra's rule. It is searched anew several times a second,
//! so who misses an exit is led on from where that took them.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    f32::consts::PI,
};

use avian3d::prelude::{Position, Rotation};
use bevy::{
    input::{ButtonState, InputSystems, keyboard::{Key, KeyboardInput}},
    prelude::*,
    ui::UiTransform,
};

use crate::{
    autobahn::Road,
    controls::{Player, read_input},
    game::{Banner, Game, Mode},
    hud::{Hud, UI_DIM, UI_PANEL, UI_RED},
    junction::{LANE, OPEN, ROOFED},
    letters,
    route::{self, SCALE, Way},
};

/// On which way, of [`route::ways`], going which way along it, and where.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub way: usize,
    pub side: f64,
    pub t: f64,
}

/// A stretch of one way, from and to which `t`, and the exit at its end.
#[derive(Clone, PartialEq, Debug)]
pub struct Leg {
    pub way: usize,
    pub from: f64,
    pub to: f64,
    pub exit: Option<usize>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Route {
    pub legs: Vec<Leg>,
    /// The whole of it, m.
    pub far: f64,
}

impl Route {
    /// The ways' numbers, one after another.
    pub fn via(&self) -> Vec<&'static str> {
        let mut all: Vec<&str> = Vec::new();
        for leg in &self.legs {
            let w = &route::ways()[leg.way];
            let number = w.road(w.along((leg.from + leg.to) / 2.0) / 1000.0);
            if all.last() != Some(&number) {
                all.push(number);
            }
        }
        all
    }

}

/// Real kilometres.
pub fn real(metres: f64) -> f64 {
    metres / 1000.0 * SCALE
}

/// A change costs its own length, and a little for the trouble.
const CHANGE: f64 = OPEN * 2.0 + ROOFED + 500.0;
/// To change lanes from one slip road to the next takes so much, m.
const WEAVE: f64 = 250.0;

/// Every city, and where it is: on which ways, at which `t`.
pub fn cities() -> &'static BTreeMap<&'static str, Vec<(usize, f64)>> {
    static ALL: std::sync::OnceLock<BTreeMap<&'static str, Vec<(usize, f64)>>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: BTreeMap<&'static str, Vec<(usize, f64)>> = BTreeMap::new();
        for (i, w) in route::ways().iter().enumerate() {
            for stop in w.stops() {
                all.entry(stop.name.as_str()).or_default().push((i, w.at(stop.km * 1000.0)));
            }
        }
        all
    })
}

/// The shortest way from a place to a city.
pub fn find(from: Place, goal: &str) -> Option<Route> {
    let ways = route::ways();
    let goals = cities().get(goal)?;
    // The best so far to every exit, and from which one; and to the goal.
    let mut best: Vec<Vec<(f64, Option<(usize, usize)>)>> = ways.iter().map(|w| vec![(f64::MAX, None); w.horns.len()]).collect();
    let mut end: Option<(f64, Option<(usize, usize)>, f64)> = None;
    let mut open: BinaryHeap<Reverse<(u64, usize, usize)>> = BinaryHeap::new();
    let mut spread = |place: Place, cost: f64, over: Option<(usize, usize)>, room: f64, open: &mut BinaryHeap<Reverse<(u64, usize, usize)>>, best: &mut Vec<Vec<(f64, Option<(usize, usize)>)>>| {
        for (_, t) in goals.iter().filter(|g| g.0 == place.way) {
            let far = (t - place.t) * place.side;
            if far > 0.0 && end.is_none_or(|e| cost + far < e.0) {
                end = Some((cost + far, over, *t));
            }
        }
        for (n, horn) in ways[place.way].horns.iter().enumerate().filter(|(_, h)| h.exit && h.side == place.side) {
            let far = (horn.nose - place.t) * place.side;
            if far > room && cost + far < best[place.way][n].0 {
                best[place.way][n] = (cost + far, over);
                open.push(Reverse(((cost + far) as u64, place.way, n)));
            }
        }
        end.map_or(f64::MAX, |e| e.0)
    };
    let mut enough = spread(from, 0.0, None, 20.0, &mut open, &mut best);
    while let Some(Reverse((cost, way, n))) = open.pop() {
        let known = best[way][n].0;
        if known >= enough {
            break;
        }
        if cost < known as u64 {
            continue;
        }
        let (way2, m) = ways[way].horns[n].pair;
        let entry = &ways[way2].horns[m];
        enough = spread(Place { way: way2, side: entry.side, t: entry.nose }, known + CHANGE, Some((way, n)), WEAVE, &mut open, &mut best);
    }
    let (far, mut over, mut to) = end?;
    let mut legs = Vec::new();
    let mut exit = None;
    while let Some((way, n)) = over {
        let (way2, m) = ways[way].horns[n].pair;
        legs.push(Leg { way: way2, from: ways[way2].horns[m].nose, to, exit });
        (to, exit) = (ways[way].horns[n].nose, Some(n));
        over = best[way][n].1;
    }
    legs.push(Leg { way: from.way, from: from.t, to, exit });
    legs.reverse();
    Some(Route { legs, far })
}

/// Which way to set out from a place for a city, 1 or −1.
pub fn better(from: Place, goal: &str) -> Option<f64> {
    [1.0, -1.0].into_iter().filter_map(|side| Some((find(Place { side, ..from }, goal)?.far, side))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
}

/// Where one wants to go, and how.
#[derive(Resource, Default)]
pub struct Navi {
    pub goal: Option<String>,
    pub route: Option<Route>,
    pub place: Option<Place>,
    /// To the next exit, m.
    pub left: f64,
    /// Until it is searched again, s.
    wait: f32,
    /// The exit last spoken of, and how often.
    said: (Option<(usize, usize)>, u8),
}

impl Navi {
    /// A new drive begins.
    pub fn fresh(&mut self) {
        *self = Navi { goal: self.goal.take(), ..default() };
    }

    pub fn go(&mut self, goal: Option<String>) {
        *self = Navi { goal, ..default() };
    }

    /// The next exit to take, if it is one of this way's.
    pub fn exit(&self, way: usize) -> Option<usize> {
        self.route.as_ref()?.legs.first().filter(|leg| leg.way == way)?.exit
    }

    fn next(&self) -> Option<(usize, usize)> {
        let leg = self.route.as_ref()?.legs.first()?;
        Some((leg.way, leg.exit?))
    }
}

/// Blue, as the signs are.
const BLUE: Color = Color::srgb(0.55, 0.78, 1.0);

/// Looks where one is and says where to go.
pub fn guide(time: Res<Time>, road: Res<Road>, mut navi: ResMut<Navi>, mut banner: Option<ResMut<Banner>>, car: Single<(&Position, &Rotation), With<Player>>) {
    if navi.goal.is_none() {
        if navi.route.is_some() {
            navi.route = None;
        }
        return;
    }
    navi.wait -= time.delta_secs();
    if navi.wait > 0.0 {
        return;
    }
    navi.wait = 0.2;
    let goal = navi.goal.clone().unwrap();
    let place = road.place(car.0.0, car.1.0 * Vec3::NEG_Z);
    let slip = road.leaving(car.0.0).is_some();
    let was = navi.place.replace(place).filter(|was| was.way == place.way && (was.t - place.t).abs() < 200.0);
    let there = cities().get(goal.as_str()).is_some_and(|all| all.iter().any(|(way, t)| *way == place.way && !slip && was.is_some_and(|was| (was.t - t) * (place.t - t) <= 0.0)));
    if there {
        if let Some(banner) = &mut banner {
            banner.say(format!("{goal}\nYOU HAVE ARRIVED"), Color::srgb(1.0, 0.85, 0.3), 8.0);
        }
        navi.go(None);
        return;
    }
    let before = navi.next();
    navi.route = find(place, &goal);
    let next = navi.next();
    navi.left = navi.route.as_ref().map_or(0.0, |r| (r.legs[0].to - r.legs[0].from).abs());
    let Some(banner) = &mut banner else { return };
    // It went by: another way there is, always.
    if let Some((way, n)) = before
        && before != next
        && way == place.way
        && !slip
        && (route::ways()[way].horns[n].nose - place.t) * place.side < 20.0
    {
        banner.say("NEW ROUTE", BLUE, 2.0);
    }
    let Some((way, n)) = next else { return };
    if navi.said.0 != next {
        navi.said = (next, 0);
    }
    let horn = &route::ways()[way].horns[n];
    let words = if horn.turns { "TURN ROUND".to_string() } else { format!("{}  {}", horn.number, horn.toward[0]) };
    if navi.left < LANE + 90.0 && navi.said.1 < 2 {
        navi.said.1 = 2;
        banner.say(format!("EXIT NOW\n{words}"), BLUE, 3.0);
    } else if navi.left < 1050.0 && navi.said.1 < 1 {
        navi.said.1 = 1;
        banner.say(format!("IN {}\n{words}", say(navi.left).to_uppercase()), BLUE, 3.0);
    }
}

/// Where one picks a city.
#[derive(Resource, Default)]
pub struct Picker {
    pub open: bool,
    /// It has the keys, or had them this frame.
    pub busy: bool,
    typed: String,
    at: usize,
}

impl Picker {
    pub fn show(&mut self, now: Option<&str>) {
        *self = Picker { open: true, ..default() };
        self.at = now.and_then(|now| self.list().iter().position(|c| *c == Some(now))).unwrap_or(0);
    }

    /// What there is to pick from: nowhere, then the cities that fit.
    fn list(&self) -> Vec<Option<&'static str>> {
        if self.typed.is_empty() {
            return std::iter::once(None).chain(cities().keys().map(|c| Some(*c))).collect();
        }
        let typed = self.typed.to_uppercase();
        // Who has no umlauts on the keys writes KOLN, or KOELN.
        let fold = |s: &str, e: &str| s.replace('Ä', &format!("A{e}")).replace('Ö', &format!("O{e}")).replace('Ü', &format!("U{e}")).replace('ß', "SS");
        let fits = |city: &str, begins: bool| {
            ["", "e"].map(|e| e.to_uppercase()).iter().any(|e| {
                let (city, typed) = (fold(city, e), fold(&typed, e));
                if begins { city.starts_with(&typed) } else { city.contains(&typed) }
            })
        };
        let first: Vec<_> = cities().keys().filter(|c| fits(c, true)).collect();
        let rest = cities().keys().filter(|c| !first.contains(c) && fits(c, false));
        first.iter().copied().chain(rest).map(|c| Some(*c)).collect()
    }
}

/// For systems that listen to keys.
pub fn picking(picker: Option<Res<Picker>>) -> bool {
    picker.is_some_and(|p| p.busy)
}

pub struct NaviPlugin;

impl Plugin for NaviPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Navi>()
            .init_resource::<Picker>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, pick.after(InputSystems).before(read_input))
            .add_systems(Update, (panel, list));
    }
}

/// `N` opens the list; what is typed there goes nowhere else.
pub fn pick(
    mut typed: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut signs: ResMut<ButtonInput<Key>>,
    pads: Query<&Gamepad>,
    mut game: ResMut<Game>,
    mut picker: ResMut<Picker>,
    mut navi: ResMut<Navi>,
    mut clock: ResMut<Time<Virtual>>,
    mut stick: Local<bool>,
) {
    let pad = |b: GamepadButton| pads.iter().any(|p| p.just_pressed(b));
    if !picker.open {
        picker.busy = false;
        typed.clear();
        if game.mode == Mode::Autobahn && !game.paused && !game.results && (keys.just_pressed(KeyCode::KeyN) || pad(GamepadButton::LeftThumb)) {
            picker.show(navi.goal.as_deref());
            picker.busy = true;
            clock.pause();
            keys.reset_all();
            signs.reset_all();
        }
        return;
    }
    picker.busy = true;
    let key = |k: KeyCode| keys.just_pressed(k);
    let tilt = pads.iter().next().map_or(0.0, |p| p.get(GamepadAxis::LeftStickY).unwrap_or(0.0));
    let flicked = tilt.abs() > 0.6 && !*stick;
    *stick = tilt.abs() > 0.4;
    let mut step = 0i32;
    step += (key(KeyCode::ArrowDown) || pad(GamepadButton::DPadDown) || (flicked && tilt < 0.0)) as i32;
    step -= (key(KeyCode::ArrowUp) || pad(GamepadButton::DPadUp) || (flicked && tilt > 0.0)) as i32;
    step += 10 * ((key(KeyCode::PageDown) || pad(GamepadButton::RightTrigger)) as i32 - (key(KeyCode::PageUp) || pad(GamepadButton::LeftTrigger)) as i32);
    let (enter, away) = (key(KeyCode::Enter) || key(KeyCode::NumpadEnter) || pad(GamepadButton::South), key(KeyCode::Escape) || pad(GamepadButton::East));
    for event in typed.read().filter(|e| e.state == ButtonState::Pressed) {
        match &event.logical_key {
            Key::Character(c) if picker.typed.chars().count() < 20 && c.chars().all(|c| c.is_alphabetic() || c == '-') => {
                picker.typed.push_str(c);
                picker.at = 0;
            }
            Key::Backspace => {
                picker.typed.pop();
                picker.at = 0;
            }
            _ => {}
        }
    }
    keys.reset_all();
    signs.reset_all();
    let list = picker.list();
    if step != 0 && !list.is_empty() {
        picker.at = (picker.at as i32 + step).rem_euclid(list.len() as i32) as usize;
    }
    if enter && let Some(goal) = list.get(picker.at) {
        navi.go(goal.map(str::to_string));
    }
    if away || (enter && !list.is_empty()) {
        picker.open = false;
        if game.mode == Mode::Autobahn {
            clock.unpause();
        }
        // The menu shows it.
        game.set_changed();
    }
}

#[derive(Component)]
struct PanelRoot;

#[derive(Component)]
struct ArrowImage;

#[derive(Component)]
struct FarText;

#[derive(Component)]
struct TowardText;

#[derive(Component)]
struct GoalText;

#[derive(Component)]
struct ListRoot;

/// An arrow that points up.
fn arrow() -> Image {
    letters::picture(96, |uv| {
        let p = Vec2::new((uv.x - 0.5).abs(), uv.y);
        let head = p.y > 0.08 && p.y < 0.52 && p.x < (p.y - 0.08) * 0.80;
        let shaft = p.y >= 0.45 && p.y < 0.92 && p.x < 0.11;
        [1.0, 1.0, 1.0, (head || shaft) as i32 as f32]
    })
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let words = |size: f32, color: Color| (Text::new(""), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color), TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.6) });
    commands
        .spawn((Hud, Visibility::default(), Node { position_type: PositionType::Absolute, top: px(14), width: percent(100), justify_content: JustifyContent::Center, ..default() }))
        .with_child((
            PanelRoot,
            Node { display: Display::None, padding: UiRect::axes(px(16), px(9)), column_gap: px(16), align_items: AlignItems::Center, border_radius: BorderRadius::all(px(10)), ..default() },
            BackgroundColor(Color::srgba(0.02, 0.10, 0.30, 0.80)),
            children![
                (ArrowImage, ImageNode::new(images.add(arrow())), Node { width: px(46), height: px(46), ..default() }),
                (
                    Node { flex_direction: FlexDirection::Column, ..default() },
                    children![
                        (FarText, words(23.0, Color::WHITE)),
                        (TowardText, words(17.0, Color::WHITE)),
                        (GoalText, words(13.0, UI_DIM)),
                    ]
                ),
            ],
        ));
}

/// Metres as one says them.
fn say(metres: f64) -> String {
    match metres {
        m if m < 1000.0 => format!("{:.0} m", (m / 50.0).round() * 50.0),
        m if m < 10_000.0 => format!("{:.1} km", m / 1000.0),
        m => format!("{:.0} km", m / 1000.0),
    }
}

/// What to do next, top middle.
fn panel(
    navi: Res<Navi>,
    game: Res<Game>,
    mut root: Single<&mut Node, With<PanelRoot>>,
    mut arrow: Single<&mut UiTransform, With<ArrowImage>>,
    mut texts: ParamSet<(Single<&mut Text, With<FarText>>, Single<&mut Text, With<TowardText>>, Single<&mut Text, With<GoalText>>)>,
) {
    let route = navi.route.as_ref().filter(|_| game.mode == Mode::Autobahn);
    let display = if route.is_some() { Display::Flex } else { Display::None };
    if root.display != display {
        root.display = display;
    }
    let (Some(route), Some(goal)) = (route, &navi.goal) else { return };
    let (turn, far, toward) = match navi.next() {
        Some((way, n)) => {
            let horn = &route::ways()[way].horns[n];
            let toward = if horn.turns { "turn round at the exit".into() } else { format!("{}  {}", horn.number, horn.toward.join(", ")) };
            let near = navi.left < 1500.0;
            (if !near { 0.0 } else if horn.turns { PI } else { PI / 4.0 }, say(navi.left), toward)
        }
        None => (0.0, say(route.far), format!("straight on to {goal}")),
    };
    let to = Rot2::radians(turn);
    if arrow.rotation != to {
        arrow.rotation = to;
    }
    // By the kilometres of the boards beside the road, at 130 km/h.
    let minutes = (route.far / 1000.0 / 130.0 * 60.0).ceil();
    let all = format!("{goal}  {}, {minutes:.0} min   {}", say(route.far), route.via().join(" > "));
    let put = |text: &mut Text, words: String| {
        if text.0 != words {
            text.0 = words;
        }
    };
    put(&mut texts.p0(), far);
    put(&mut texts.p1(), toward);
    put(&mut texts.p2(), all);
}

/// Draws the list of cities while one picks.
fn list(mut commands: Commands, picker: Res<Picker>, navi: Res<Navi>, game: Res<Game>, roots: Query<Entity, With<ListRoot>>, mut drawn: Local<Option<(String, usize)>>) {
    let now = picker.open.then(|| (picker.typed.clone(), picker.at));
    if *drawn == now {
        return;
    }
    *drawn = now;
    for root in &roots {
        commands.entity(root).despawn();
    }
    if !picker.open {
        return;
    }
    const ROWS: usize = 13;
    let all = picker.list();
    let first = picker.at.saturating_sub(ROWS / 2).min(all.len().saturating_sub(ROWS));
    let text = |size: f32, color: Color, words: String| (Text::new(words), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color));
    // How far it is to the one that is picked, from here or from where the
    // menu says.
    let picked = all.get(picker.at).copied().flatten();
    let from = if game.mode == Mode::Autobahn { navi.place_or(&game) } else { game.departure() };
    let route = picked.and_then(|city| if game.mode == Mode::Autobahn && navi.place.is_some() { find(from, city) } else { find(Place { side: better(from, city)?, ..from }, city) });
    let words = match (&route, picked) {
        (Some(route), _) => format!("{:.0} km here, {:.0} km in the world   {}", route.far / 1000.0, real(route.far), route.via().join(" > ")),
        (None, Some(_)) => "one is there already".into(),
        _ => "no navigation".into(),
    };
    commands
        .spawn((
            ListRoot,
            Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            GlobalZIndex(20),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.62)),
        ))
        .with_children(|root| {
            root.spawn((Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(14)), width: px(620), border_radius: BorderRadius::all(px(8)), ..default() }, BackgroundColor(UI_PANEL))).with_children(|panel| {
                panel.spawn((text(26.0, Color::WHITE, "Where to?".into()), Node { margin: UiRect::axes(px(12), px(4)), ..default() }));
                panel.spawn((text(19.0, BLUE, format!("{}_", picker.typed.to_uppercase())), Node { margin: UiRect::axes(px(12), px(4)), ..default() }));
                for (k, city) in all.iter().enumerate().skip(first).take(ROWS) {
                    let on = k == picker.at;
                    let line = match city {
                        Some(city) => {
                            let mut numbers: Vec<&str> = cities()[city].iter().map(|&(way, t)| at(&route::ways()[way], t)).collect();
                            numbers.dedup();
                            format!("{city:<22} {}", numbers.join(" "))
                        }
                        None => "nowhere, just drive".into(),
                    };
                    panel
                        .spawn((Node { padding: UiRect::axes(px(12), px(2)), border_radius: BorderRadius::all(px(5)), ..default() }, BackgroundColor(if on { UI_RED } else { Color::NONE })))
                        .with_child(text(18.0, if on { Color::WHITE } else { UI_DIM }, line));
                }
                if all.is_empty() {
                    panel.spawn((text(18.0, UI_DIM, "no such city on the way".into()), Node { margin: UiRect::axes(px(12), px(2)), ..default() }));
                }
                panel.spawn((text(15.0, Color::WHITE, words), Node { margin: UiRect { left: px(12), top: px(10), ..default() }, ..default() }));
                panel.spawn((text(13.0, UI_DIM, "type a name     up and down: choose     Enter: go there     Esc: leave it".into()), Node { margin: UiRect { left: px(12), top: px(8), ..default() }, ..default() }));
            });
        });
}

fn at(w: &'static Way, t: f64) -> &'static str {
    w.road(w.along(t) / 1000.0)
}

impl Navi {
    fn place_or(&self, game: &Game) -> Place {
        self.place.unwrap_or_else(|| game.departure())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From anywhere to everywhere, and over nothing but exits there are.
    #[test]
    fn one_can_drive_the_whole_map() {
        let from = std::time::Instant::now();
        let (mut all, mut longest) = (0, 0.0f64);
        for (i, w) in route::ways().iter().enumerate() {
            for side in [1.0, -1.0] {
                for km in [0.3, w.length() * 0.5, w.length() - 0.3] {
                    let start = Place { way: i, side, t: w.at(km * 1000.0) };
                    for city in cities().keys() {
                        let route = find(start, city).unwrap_or_else(|| panic!("no way from {} km {km:.0} to {city}", w.name));
                        for pair in route.legs.windows(2) {
                            let horn = &route::ways()[pair[0].way].horns[pair[0].exit.unwrap()];
                            let entry = &route::ways()[pair[1].way].horns[horn.pair.1];
                            assert!(horn.exit && horn.pair.0 == pair[1].way && entry.nose == pair[1].from && horn.nose == pair[0].to);
                            assert!((pair[1].to - pair[1].from) * entry.side > 0.0 && (pair[0].to - pair[0].from) * horn.side > 0.0, "backwards to {city}");
                        }
                        assert!(route.legs.last().unwrap().exit.is_none());
                        (all, longest) = (all + 1, longest.max(route.far));
                    }
                }
            }
        }
        println!("{all} routes, {:.2} ms each, the longest {:.0} km", from.elapsed().as_secs_f64() * 1000.0 / all as f64, longest / 1000.0);
    }

    #[test]
    fn it_finds_the_roads_one_would_take() {
        let place = |key: &str, city: &str| {
            let way = route::named(key);
            let w = &route::ways()[way];
            Place { way, side: 1.0, t: w.at(w.stops().iter().find(|s| s.name == city).unwrap().km * 1000.0) }
        };
        for (key, from, to) in [("a7-a81", "FLENSBURG", "MÜNCHEN"), ("a2", "HANNOVER", "KÖLN"), ("a9", "LEIPZIG", "STUTTGART"), ("a24", "HAMBURG", "FRANKFURT")] {
            let from_there = place(key, from);
            let side = better(from_there, to).unwrap();
            let route = find(Place { side, ..from_there }, to).unwrap();
            println!("{from} to {to}: {:.0} km, {}", real(route.far), route.via().join(" > "));
            assert!(route.legs.len() < 7);
        }
    }

    #[test]
    fn one_need_not_type_umlauts() {
        let first = |typed: &str| Picker { typed: typed.into(), ..default() }.list().first().copied().flatten();
        for typed in ["kol", "koel", "köl", "KÖLN"] {
            assert_eq!(first(typed), Some("KÖLN"), "{typed}");
        }
        assert_eq!(first("xyz"), None);
    }
}
