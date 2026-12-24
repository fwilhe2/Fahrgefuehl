//! The list one picks from where there is too much for a row of the menu: a
//! city, an autobahn, a time. Over the menu, or, for the navigation, over
//! the road.
//!
//! Keys type a name, the mouse points and turns its wheel, a gamepad jumps
//! from letter to letter; see [`crate::hand`].

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
};

use crate::{
    controls::read_input,
    game::{Game, Mode},
    hand::{Asked, Hand, along, under},
    hud::{UI_DIM, UI_RED},
    menu::{SOLID, Scale, hints},
    navi::{self, BLUE, Navi, Place, better, cities, find, real},
    route::{self, SCALE},
    tempomat::Tempomat,
};

/// What there is to pick from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    /// Where the navigation leads.
    Goal,
    /// Which autobahn.
    Way,
    /// Where on it to start.
    From,
    Hour,
    Tempomat,
}

pub struct Entry {
    pub words: String,
    /// Smaller, beside it.
    aside: String,
    /// One finds it by this, too.
    also: String,
}

impl Entry {
    fn new(words: impl Into<String>, aside: impl Into<String>) -> Self {
        Self { words: words.into(), aside: aside.into(), also: String::new() }
    }
}

/// As on a clock.
pub fn oclock(hour: f32) -> String {
    format!("{:02}:{:02}", hour as u32, (hour.fract() * 60.0) as u32)
}

impl List {
    fn title(self) -> &'static str {
        match self {
            List::Goal => "Where to?",
            List::Way => "Which autobahn?",
            List::From => "From where?",
            List::Hour => "At what time?",
            List::Tempomat => "How fast?",
        }
    }

    fn entries(self, game: &Game) -> Vec<Entry> {
        match self {
            List::Goal => std::iter::once(Entry::new("nowhere, just drive", ""))
                .chain(cities().iter().map(|(city, places)| {
                    let mut numbers: Vec<&str> = places.iter().map(|&(way, t)| navi::number(way, t)).collect();
                    numbers.dedup();
                    Entry::new(*city, numbers.join(" "))
                }))
                .collect(),
            List::Way => route::ways()
                .iter()
                .map(|w| {
                    let (from, to) = w.ends();
                    let also = w.stops().iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" ");
                    Entry { also, ..Entry::new(format!("{}  {from} – {to}", w.name), format!("{:.0} km", w.length() * SCALE)) }
                })
                .collect(),
            List::From => {
                let way = &route::ways()[game.road];
                let on = game.can_go_on().then(|| Entry::new("on from where I stopped", format!("km {:.0}", game.left_at)));
                way.stops().iter().map(|s| Entry::new(s.name.clone(), format!("km {:.0}", s.km))).chain(on).collect()
            }
            List::Hour => (0..24)
                .map(|h| {
                    let when = match h {
                        5..=10 => "morning",
                        11..=13 => "noon",
                        14..=17 => "afternoon",
                        18..=21 => "evening",
                        _ => "night",
                    };
                    Entry::new(oclock(h as f32), when)
                })
                .collect(),
            List::Tempomat => std::iter::once(Entry::new("off", "")).chain((Tempomat::SLOWEST..=Tempomat::FASTEST).step_by(10).map(|kmh| Entry::new(format!("{kmh} km/h"), ""))).collect(),
        }
    }

    /// Which of them it is now.
    fn now(self, game: &Game, navi: &Navi, tempomat: &Tempomat) -> usize {
        match self {
            List::Goal => navi.goal.as_deref().and_then(|goal| cities().keys().position(|c| *c == goal)).map_or(0, |k| k + 1),
            List::Way => game.road,
            List::From => game.from,
            List::Hour => game.hour as usize % 24,
            List::Tempomat if !tempomat.on => 0,
            List::Tempomat => ((tempomat.kmh - Tempomat::SLOWEST) / 10) as usize + 1,
        }
    }

    /// What the menu says it is.
    pub fn value(self, game: &Game, navi: &Navi, tempomat: &Tempomat) -> String {
        match self {
            // Maybe in between the hours: when one stopped.
            List::Hour => oclock(game.hour),
            _ => self.entries(game).into_iter().nth(self.now(game, navi, tempomat)).map_or(String::new(), |e| e.words),
        }
    }

    fn take(self, n: usize, game: &mut Game, navi: &mut Navi, tempomat: &mut Tempomat) {
        match self {
            List::Goal => navi.go(n.checked_sub(1).and_then(|n| cities().keys().nth(n)).map(|c| c.to_string())),
            List::Way => {
                game.road = n;
                game.from = if game.can_go_on() { game.way().stops().len() } else { 0 };
            }
            List::From => game.from = n,
            List::Hour => game.hour = n as f32,
            List::Tempomat => {
                if tempomat.on != (n > 0) {
                    tempomat.toggle();
                }
                if n > 0 {
                    tempomat.kmh = Tempomat::SLOWEST + 10 * (n as u32 - 1);
                }
            }
        }
    }

    /// The next one, or the one before.
    pub fn step(self, by: i32, again: bool, game: &mut Game, navi: &mut Navi, tempomat: &mut Tempomat) {
        let now = self.now(game, navi, tempomat);
        match self {
            // As fast as it was set before.
            List::Tempomat if now == 0 => tempomat.toggle(),
            // Back to the full hour first.
            List::Hour if by < 0 && game.hour.fract() > 0.0 => game.hour = game.hour.floor(),
            _ => self.take(along(now, by, self.entries(game).len(), again), game, navi, tempomat),
        }
    }

    /// What there is to say about the one picked.
    pub fn words(self, n: Option<usize>, game: &Game, navi: &Navi) -> String {
        match self {
            List::Goal => {
                let city = n.map_or(navi.goal.as_deref(), |n| n.checked_sub(1).and_then(|n| cities().keys().nth(n).copied()));
                let Some(city) = city else { return "no navigation".into() };
                // From here, or from where the menu says.
                let route = match navi.place.filter(|_| game.mode == Mode::Autobahn) {
                    Some(here) => find(here, city),
                    None => {
                        let from = game.departure();
                        better(from, city).and_then(|side| find(Place { side, ..from }, city))
                    }
                };
                route.map_or("one is there already".into(), |r| format!("{:.0} km here, {:.0} km in the world   {}", r.far / 1000.0, real(r.far), r.via().join(" > ")))
            }
            List::Way | List::From => {
                let way = &route::ways()[n.filter(|_| self == List::Way).unwrap_or(game.road)];
                format!("{:.0} km in the world, past {} cities", way.length() * SCALE, way.stops().len())
            }
            List::Hour => "a day lasts 48 minutes, and the weather comes as it comes".into(),
            List::Tempomat => "never faster than this, and slower where the signs say so".into(),
        }
    }
}

/// Rows in sight.
const ROWS: usize = 12;

#[derive(Resource, Default)]
pub struct Picker {
    pub open: Option<List>,
    /// It has the keys, or had them this frame.
    pub busy: bool,
    /// Opened at the wheel: time goes on when it closes.
    driving: bool,
    typed: String,
    at: usize,
    /// The first row in sight.
    top: usize,
}

impl Picker {
    pub fn show(&mut self, list: List, game: &Game, navi: &Navi, tempomat: &Tempomat) {
        let at = list.now(game, navi, tempomat);
        *self = Picker { open: Some(list), at, top: at.saturating_sub(ROWS / 2), ..default() };
    }

    /// Those that fit what is typed, each with its number in the whole list.
    fn fitting(&self, game: &Game) -> Vec<(usize, Entry)> {
        let Some(list) = self.open else { return Vec::new() };
        let all = list.entries(game).into_iter().enumerate();
        if self.typed.is_empty() {
            return all.collect();
        }
        // Who has no umlauts on the keys writes KOLN, or KOELN.
        let fold = |s: &str, e: &str| s.to_uppercase().replace('Ä', &format!("A{e}")).replace('Ö', &format!("O{e}")).replace('Ü', &format!("U{e}")).replace('ß', "SS");
        let either = |fits: &dyn Fn(&str) -> bool| fits("") || fits("E");
        let (first, rest): (Vec<_>, Vec<_>) = all
            .filter(|(_, e)| either(&|x| fold(&e.words, x).contains(&fold(&self.typed, x)) || fold(&e.also, x).contains(&fold(&self.typed, x))))
            .partition(|(_, e)| either(&|x| fold(&e.words, x).starts_with(&fold(&self.typed, x))));
        first.into_iter().chain(rest).collect()
    }

    /// Scrolls just so far that the one picked is in sight, and some beyond.
    fn follow(&mut self, n: usize) {
        self.top = self.top.clamp((self.at + 3).saturating_sub(ROWS), self.at.saturating_sub(2)).min(n.saturating_sub(ROWS));
    }

    /// By the wheel: the list moves, and what lies under the pointer is picked.
    fn roll(&mut self, lines: i32, n: usize) {
        let to = (self.top as i32 + lines).clamp(0, n.saturating_sub(ROWS) as i32) as usize;
        self.at = (self.at + to).saturating_sub(self.top).min(n.saturating_sub(1));
        self.top = to;
    }
}

/// The letters names begin with, for a list by the alphabet.
fn letters(list: List, all: &[(usize, Entry)]) -> Vec<(char, usize)> {
    let mut firsts: Vec<(char, usize)> = Vec::new();
    if list == List::Goal {
        for (k, (n, entry)) in all.iter().enumerate() {
            if let Some(c) = entry.words.chars().next().filter(|c| *n > 0 && firsts.last().is_none_or(|l| l.0 != *c)) {
                firsts.push((c, k));
            }
        }
    }
    firsts
}

/// For systems that listen to keys.
pub fn picking(picker: Option<Res<Picker>>) -> bool {
    picker.is_some_and(|p| p.busy)
}

pub struct PickerPlugin;

impl Plugin for PickerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Picker>().add_systems(PreUpdate, pick.after(bevy::input::InputSystems).before(read_input)).add_systems(Update, draw.after(crate::menu::choose));
    }
}

/// What the mouse can point at.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    /// The so many-th in the list as it is.
    Entry(usize),
    /// A letter, and the first of that.
    Letter(usize),
    Leave,
    Inside,
    Outside,
}

/// `N` opens the list at the wheel; what is typed there goes nowhere else.
pub fn pick(
    mut typed: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut signs: ResMut<ButtonInput<Key>>,
    pads: Query<&Gamepad>,
    spots: Query<(&Spot, &ComputedNode, &UiGlobalTransform)>,
    mut asked: ResMut<Asked>,
    mut game: ResMut<Game>,
    mut picker: ResMut<Picker>,
    mut navi: ResMut<Navi>,
    mut tempomat: ResMut<Tempomat>,
    mut clock: ResMut<Time<Virtual>>,
) {
    let Some(list) = picker.open else {
        picker.busy = false;
        typed.clear();
        let wanted = keys.just_pressed(KeyCode::KeyN) || pads.iter().any(|p| p.just_pressed(GamepadButton::West));
        if wanted && game.mode == Mode::Autobahn && !game.paused && !game.results {
            picker.show(List::Goal, &game, &navi, &tempomat);
            (picker.busy, picker.driving) = (true, true);
            clock.pause();
            keys.reset_all();
            signs.reset_all();
            asked.heard();
            asked.let_go();
        }
        return;
    };
    picker.busy = true;
    for event in typed.read().filter(|e| e.state == ButtonState::Pressed) {
        let before = picker.typed.len();
        match &event.logical_key {
            Key::Character(c) if picker.typed.chars().count() < 20 && c.chars().all(|c| c.is_alphanumeric() || "-:()".contains(c)) => picker.typed.push_str(c),
            Key::Space if before > 0 => picker.typed.push(' '),
            Key::Backspace => {
                picker.typed.pop();
            }
            _ => {}
        }
        if picker.typed.len() != before {
            (picker.at, picker.top) = (0, 0);
        }
    }
    keys.reset_all();
    signs.reset_all();

    let all = picker.fitting(&game);
    let n = all.len();
    let (mut take, mut away) = (asked.go, asked.back);
    if n > 0 {
        picker.at = picker.at.min(n - 1);
        if asked.step.y != 0 {
            picker.at = along(picker.at, asked.step.y, n, asked.again);
            picker.follow(n);
        }
        if asked.leap != 0 {
            let firsts = letters(list, &all);
            let (at, by) = (picker.at, asked.leap);
            let to = if by > 0 { firsts.iter().map(|f| f.1).find(|k| *k > at) } else { firsts.iter().rev().map(|f| f.1).find(|k| *k < at) };
            picker.at = to.unwrap_or(if firsts.is_empty() { (at as i32 + 8 * by).clamp(0, n as i32 - 1) as usize } else if by > 0 { 0 } else { n - 1 });
            picker.follow(n);
        }
    }
    if (asked.moved || asked.click || asked.wheel != 0) && let Some(cursor) = asked.cursor {
        let spot = under(cursor, &spots);
        if let Some(Spot::Entry(k)) = spot {
            picker.at = k.min(n.saturating_sub(1));
        }
        if asked.click {
            match spot {
                Some(Spot::Entry(_)) => take = true,
                Some(Spot::Letter(k)) => {
                    picker.at = k.min(n.saturating_sub(1));
                    picker.top = picker.at.min(n.saturating_sub(ROWS));
                }
                Some(Spot::Leave | Spot::Outside) => away = true,
                Some(Spot::Inside) | None => {}
            }
        }
    }
    // After looking what is under the pointer: that was before it moved on.
    if asked.wheel != 0 && !asked.click && n > 0 {
        picker.roll(3 * asked.wheel, n);
    }
    asked.heard();
    if take && let Some((k, _)) = all.get(picker.at) {
        list.take(*k, &mut game, &mut navi, &mut tempomat);
        away = true;
    }
    if away {
        picker.open = None;
        asked.let_go();
        if picker.driving {
            clock.unpause();
        }
    }
}

#[derive(Component)]
struct Root;

/// Draws the list, afresh whenever something in it changes.
fn draw(mut commands: Commands, picker: Res<Picker>, navi: Res<Navi>, game: Res<Game>, asked: Res<Asked>, scale: Scale, roots: Query<Entity, With<Root>>, mut drawn: Local<String>) {
    let k = scale.now();
    let now = picker.open.map_or(String::new(), |list| format!("{list:?} {} {} {} {:?} {k}", picker.typed, picker.at, picker.top, asked.hand));
    if *drawn == now {
        return;
    }
    *drawn = now;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Some(list) = picker.open else { return };
    let px = |v: f32| Val::Px(v * k);
    let text = |size: f32, color: Color, words: String| (Text::new(words), TextFont { font_size: FontSize::Px((size * k).round()), ..default() }, TextColor(color));
    let round = BorderRadius::all(px(5.0));
    let all = picker.fitting(&game);
    let firsts = letters(list, &all);
    let picked = all.get(picker.at).map(|e| e.0);
    const HIGH: f32 = 28.0;
    commands
        .spawn((
            Root,
            Spot::Outside,
            Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            GlobalZIndex(20),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.62)),
        ))
        .with_children(|root| {
            root.spawn((Spot::Inside, Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(16.0)), width: px(660.0), border_radius: BorderRadius::all(px(8.0)), ..default() }, BackgroundColor(SOLID.with_alpha(0.98)))).with_children(|panel| {
                panel.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, margin: UiRect::axes(px(12.0), px(2.0)), ..default() }).with_children(|head| {
                    head.spawn(text(26.0, Color::WHITE, list.title().into()));
                    head.spawn((Spot::Leave, Node { padding: UiRect::axes(px(10.0), px(3.0)), border_radius: round, ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.10)))).with_child(text(18.0, UI_DIM, "×".into()));
                });
                let typed = if picker.typed.is_empty() { (if matches!(asked.hand, Hand::Pad(_)) { " " } else { "type to search" }.to_string(), UI_DIM.with_alpha(0.45)) } else { (format!("{}_", picker.typed.to_uppercase()), BLUE) };
                panel.spawn((text(18.0, typed.1, typed.0), Node { margin: UiRect::axes(px(12.0), px(4.0)), ..default() }));
                if !firsts.is_empty() {
                    let here = firsts.iter().rposition(|f| f.1 <= picker.at);
                    panel.spawn(Node { margin: UiRect::axes(px(6.0), px(4.0)), ..default() }).with_children(|row| {
                        for (i, (letter, first)) in firsts.iter().enumerate() {
                            let on = here == Some(i);
                            row.spawn((Spot::Letter(*first), Node { padding: UiRect::axes(px(6.0), px(3.0)), border_radius: round, ..default() }, BackgroundColor(if on { UI_RED } else { Color::NONE })))
                                .with_child(text(16.0, if on { Color::WHITE } else { UI_DIM }, letter.to_string()));
                        }
                    });
                }
                // As high with one name as with a hundred: nothing moves
                // away under the mouse.
                panel.spawn(Node { height: px(HIGH * ROWS as f32), margin: UiRect::vertical(px(4.0)), ..default() }).with_children(|middle| {
                    middle.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() }).with_children(|rows| {
                        for (i, (_, entry)) in all.iter().enumerate().skip(picker.top).take(ROWS) {
                            let on = i == picker.at;
                            rows.spawn((
                                Spot::Entry(i),
                                Node { height: px(HIGH), padding: UiRect::horizontal(px(12.0)), align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween, border_radius: round, ..default() },
                                BackgroundColor(if on { UI_RED } else { Color::NONE }),
                            ))
                            .with_children(|row| {
                                row.spawn(text(18.0, if on { Color::WHITE } else { UI_DIM }, entry.words.clone()));
                                row.spawn(text(15.0, if on { Color::WHITE } else { UI_DIM.with_alpha(0.6) }, entry.aside.clone()));
                            });
                        }
                        if all.is_empty() {
                            rows.spawn((text(18.0, UI_DIM, "nothing like that here".into()), Node { margin: UiRect::axes(px(12.0), px(2.0)), ..default() }));
                        }
                    });
                    // How much of it that is.
                    if all.len() > ROWS {
                        let part = |n: usize| percent(100.0 * n as f32 / all.len() as f32);
                        middle.spawn((Node { width: px(4.0), height: percent(100), margin: UiRect::left(px(8.0)), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.08)))).with_child((
                            Node { position_type: PositionType::Absolute, width: percent(100), top: part(picker.top), height: part(ROWS), ..default() },
                            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.45)),
                        ));
                    }
                });
                panel.spawn((text(15.0, Color::WHITE, picked.map_or(String::new(), |n| list.words(Some(n), &game, &navi))), Node { margin: UiRect::axes(px(12.0), px(6.0)), min_height: px(20.0), ..default() }));
                let keys: Vec<(String, &str)> = match asked.hand {
                    Hand::Keys => vec![("↑ ↓".into(), "choose"), ("Enter".into(), "take it"), ("Esc".into(), "leave it")],
                    Hand::Mouse => vec![("Click".into(), "take it"), ("Wheel".into(), "up and down"), ("Right click".into(), "leave it")],
                    Hand::Pad(make) => {
                        let ([a, b, ..], [lb, rb, ..]) = (make.four(), make.shoulders());
                        vec![("Stick".into(), "choose"), (format!("{lb} {rb}"), if firsts.is_empty() { "further" } else { "next letter" }), (a.into(), "take it"), (b.into(), "leave it")]
                    }
                };
                hints(panel, k, &keys);
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(list: List, typed: &str) -> Picker {
        Picker { open: Some(list), typed: typed.into(), ..default() }
    }

    #[test]
    fn one_need_not_type_umlauts() {
        let first = |typed: &str| picker(List::Goal, typed).fitting(&Game::default()).into_iter().next().map(|e| e.1.words);
        for typed in ["kol", "koel", "köl", "KÖLN"] {
            assert_eq!(first(typed).as_deref(), Some("KÖLN"), "{typed}");
        }
        assert_eq!(first("xyz"), None);
    }

    #[test]
    fn a_way_is_found_by_its_cities() {
        let found: Vec<String> = picker(List::Way, "leipzig").fitting(&Game::default()).into_iter().map(|e| e.1.words).collect();
        assert!(!found.is_empty() && found.iter().all(|w| !w.starts_with("A20")) && found.iter().any(|w| w.starts_with("A9")), "{found:?}");
    }

    /// Whatever is taken is what it is then.
    #[test]
    fn every_entry_can_be_taken() {
        let (mut game, mut navi, mut tempomat) = (Game { hour: 10.7, ..default() }, Navi::default(), Tempomat::default());
        for list in [List::Goal, List::Way, List::From, List::Hour, List::Tempomat] {
            for n in 0..list.entries(&game).len() {
                list.take(n, &mut game, &mut navi, &mut tempomat);
                assert_eq!(list.now(&game, &navi, &tempomat), n, "{list:?}");
                assert_eq!(list.value(&game, &navi, &tempomat), list.entries(&game)[n].words);
            }
        }
    }

    #[test]
    fn the_one_picked_is_in_sight() {
        let mut picker = Picker::default();
        for (n, step) in [(5, 1), (40, 1), (40, -1), (13, 1), (12, -1)] {
            (picker.at, picker.top) = (0, 0);
            for _ in 0..90 {
                picker.at = along(picker.at, step, n, false);
                picker.follow(n);
                assert!((picker.top..picker.top + ROWS).contains(&picker.at) && picker.top + ROWS.min(n) <= n, "{} of {n}, from {}", picker.at, picker.top);
            }
        }
        // The wheel leaves the pointer on the same row.
        (picker.at, picker.top) = (12, 10);
        picker.roll(3, 40);
        assert_eq!((picker.at, picker.top), (15, 13));
        picker.roll(-90, 40);
        assert_eq!((picker.at, picker.top), (2, 0));
    }

    /// Even when the mouse moves while its wheel turns.
    #[test]
    fn the_wheel_picks_what_is_under_the_pointer() {
        for (moved, click, end) in [(false, false, (8, 3)), (true, false, (8, 3)), (true, true, (5, 0))] {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins).add_message::<KeyboardInput>().add_systems(Update, pick);
            app.init_resource::<ButtonInput<KeyCode>>().init_resource::<ButtonInput<Key>>().init_resource::<Navi>().init_resource::<Tempomat>();
            app.insert_resource(Game::default()).insert_resource(Picker { open: Some(List::Goal), ..default() });
            let mut asked = Asked::default();
            (asked.wheel, asked.moved, asked.click, asked.cursor) = (1, moved, click, Some(Vec2::new(301.0, 202.0)));
            app.insert_resource(asked);
            app.world_mut().spawn((Spot::Entry(5), ComputedNode { size: Vec2::splat(20.0), ..default() }, UiGlobalTransform::from_xy(300.0, 200.0)));
            app.update();
            let picker = app.world().resource::<Picker>();
            assert_eq!((picker.at, picker.top), end);
            // A click takes what was seen, and that is it.
            assert_eq!(picker.open.is_none(), click);
        }
    }
}
