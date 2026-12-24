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
use bevy::{prelude::*, ui::UiTransform};

use crate::{
    autobahn::Road,
    controls::Player,
    game::{Banner, Game, Mode},
    hud::{Hud, UI_DIM},
    junction::{LANE, OPEN, ROOFED},
    letters,
    route::{self, SCALE},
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
pub const BLUE: Color = Color::srgb(0.55, 0.78, 1.0);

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

pub struct NaviPlugin;

impl Plugin for NaviPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Navi>()
            .add_systems(Startup, setup)
            .add_systems(Update, panel);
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

/// The number the signs have there: some ways go by two.
pub fn number(way: usize, t: f64) -> &'static str {
    let w = &route::ways()[way];
    w.road(w.along(t) / 1000.0)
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
}
