//! Over the picture: revs and speed, boost, the race, lap times, a map.

use std::f32::consts::PI;

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
    ui::UiTransform,
};

use crate::{
    autobahn::Road,
    bodywork::Livery,
    car::{CarSpec, CarState},
    circuit::{Circuit, LapTimer, clock},
    controls::{Bot, Player},
    game::{Banner, Game, Mode},
    letters,
    level::Level,
    navi::Navi,
    photo::Photo,
    race::{Phase, Race, Racer},
    route::{self, Way},
    replay::Tape,
    score::{Drifts, Ghost, Ghosts},
    tracks::TRACKS,
};

pub const UI_PANEL: Color = Color::srgba(0.03, 0.035, 0.05, 0.62);
pub const UI_RED: Color = Color::srgb(0.80, 0.07, 0.06);
pub const UI_DIM: Color = Color::srgba(0.86, 0.88, 0.92, 0.88);
const AMBER: Color = Color::srgb(1.0, 0.72, 0.15);
const CYAN: Color = Color::srgb(0.25, 0.85, 1.0);

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).init_resource::<Notes>().add_systems(PreUpdate, fit).add_systems(Update, (visible, dial, boost, standings, times, middle, (chart, network).chain().run_if(resource_exists::<Level>), map.run_if(resource_exists::<Chart>)));
    }
}

/// Everything here, hidden in the menu.
#[derive(Component)]
pub struct Hud;

/// One of the rev counter's marks, 0 to 1 round the dial.
#[derive(Component)]
struct Mark(f32);

/// A digit of the speed: hundreds first.
#[derive(Component)]
struct Digit(u32);

#[derive(Component)]
struct GearText;

#[derive(Component)]
struct BoostFill;

#[derive(Component)]
struct BoostWord;

#[derive(Component)]
struct PlaceText;

#[derive(Component)]
struct FieldText;

#[derive(Component)]
struct ListText(usize);

#[derive(Component)]
struct ListRow(usize);

#[derive(Component)]
struct TimesText;

#[derive(Component)]
struct DriftText;

#[derive(Component)]
struct BannerText;

#[derive(Component)]
struct CountImage;

#[derive(Component)]
struct MapPanel;

#[derive(Component)]
struct MapImage;

/// Whose map it is.
#[derive(Component)]
struct Credit;

/// What the map shows, x and z from and to; without it there is none.
#[derive(Resource)]
pub struct Chart(pub Vec2, pub Vec2);

/// Shown on the map, in this colour, besides the cars.
#[derive(Component)]
pub struct OnMap(pub Color);

/// Lines for the panel top right, where no laps are timed.
#[derive(Resource, Default)]
pub struct Notes(pub Vec<String>);

/// The map of the country, with the way to go on it: this one, or the
/// navigation's. Drawn anew, beside the game, whenever that is another.
fn network(road: Option<Res<Road>>, navi: Res<Navi>, chart: Option<Res<Chart>>, mut images: ResMut<Assets<Image>>, mut map: Single<&mut ImageNode, With<MapImage>>, mut shown: Local<Vec<(usize, i64)>>, mut drawing: Local<Option<Task<Image>>>) {
    let (Some(road), Some(chart)) = (road, chart) else {
        shown.clear();
        *drawing = None;
        return;
    };
    if let Some(image) = drawing.as_mut().and_then(|task| block_on(poll_once(task))) {
        *drawing = None;
        map.image = images.add(image);
    }
    // Where the first leg begins changes all the time: what is behind stays.
    let legs = navi.route.as_ref().map(|r| r.legs.as_slice()).unwrap_or_default();
    let now: Vec<(usize, i64)> = if legs.is_empty() { vec![(road.index(), 0)] } else { legs.iter().map(|leg| (leg.way, leg.to as i64)).collect() };
    if *shown == now || drawing.is_some() {
        return;
    }
    let ways = route::ways();
    let km = |way: usize, t: f64| ways[way].along(t) / 1000.0;
    let own: Vec<(&'static Way, f64, f64)> = if legs.is_empty() { vec![(road.way, 0.0, road.way.length())] } else { legs.iter().map(|leg| (&ways[leg.way], km(leg.way, leg.from), km(leg.way, leg.to))).collect() };
    *shown = now;
    let chart = Chart(chart.0, chart.1);
    *drawing = Some(AsyncComputeTaskPool::get().spawn(async move { route::map_image(&own, |p| on_map(&chart, p)) }));
}

/// Draws the map of the place gone to.
fn chart(mut commands: Commands, level: Res<Level>, circuit: Option<Res<Circuit>>, mut images: ResMut<Assets<Image>>, mut map: Single<&mut ImageNode, With<MapImage>>, mut panel: Single<&mut Node, (With<MapPanel>, Without<Credit>)>, mut credit: Single<&mut Node, With<Credit>>) {
    if !level.is_changed() {
        return;
    }
    credit.display = if *level == Level::Autobahn { Display::Flex } else { Display::None };
    let (chart, image) = match (&circuit, *level) {
        (Some(circuit), _) => {
            let (low, high) = circuit.bounds();
            let chart = Chart(low, high);
            let image = map_image(circuit, &chart);
            (Some(chart), Some(image))
        }
        (None, Level::Stadium) => (Some(Chart(-crate::stadium::HALF, crate::stadium::HALF)), Some(crate::stadium::map_image())),
        (None, Level::Autobahn) => {
            let (low, high) = route::chart();
            // Empty, until `network` has drawn it.
            (Some(Chart(low, high)), Some(letters::picture(4, |_| [0.0; 4])))
        }
        _ => (None, None),
    };
    panel.display = if chart.is_some() { Display::Flex } else { Display::None };
    match (chart, image) {
        (Some(chart), Some(image)) => {
            map.image = images.add(image);
            commands.insert_resource(chart);
        }
        _ => commands.remove_resource::<Chart>(),
    }
}

#[derive(Component)]
struct Dot(Entity);

#[derive(Resource)]
struct Digits(Vec<Handle<Image>>);

const DIAL: f32 = 210.0;
const MARKS: usize = 46;
const MAP: f32 = 170.0;

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>) {
    // For every text that names no other.
    let _ = fonts.insert(AssetId::default(), Font::from_bytes(epaint_default_fonts::HACK_REGULAR.to_vec()));
    let digits: Vec<_> = (0..10).map(|d| images.add(letters::image(&d.to_string()))).collect();
    let shadow = TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.6) };
    let words = |size: f32, color: Color| (Text::new(""), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color), shadow);
    let corner = |node: Node| (Hud, Visibility::default(), Node { position_type: PositionType::Absolute, ..node });

    // The dial, bottom right.
    commands
        .spawn((corner(Node { right: px(22), bottom: px(18), width: px(DIAL), height: px(DIAL), border_radius: BorderRadius::MAX, ..default() }), BackgroundColor(UI_PANEL)))
        .with_children(|dial| {
            for k in 0..MARKS {
                let f = k as f32 / (MARKS - 1) as f32;
                // From lower left round the top to the right.
                let a = (-0.78 + 1.28 * f) * PI;
                let long = k % 5 == 0;
                let (w, h) = (if long { 4.0 } else { 3.0 }, if long { 17.0 } else { 11.0 });
                let r = DIAL / 2.0 - 8.0 - h / 2.0;
                let (x, y) = (DIAL / 2.0 + a.sin() * r - w / 2.0, DIAL / 2.0 - a.cos() * r - h / 2.0);
                dial.spawn((
                    Mark(f),
                    Node { position_type: PositionType::Absolute, left: px(x), top: px(y), width: px(w), height: px(h), border_radius: BorderRadius::all(px(1)), ..default() },
                    BackgroundColor(Color::WHITE),
                    UiTransform::from_rotation(Rot2::radians(a)),
                ));
            }
            for d in 0..3u32 {
                dial.spawn((
                    Digit(d),
                    ImageNode::new(digits[0].clone()),
                    Node { position_type: PositionType::Absolute, left: px(47.0 + 41.0 * d as f32), top: px(78), width: px(34), height: px(48), ..default() },
                ));
            }
            dial.spawn((words(13.0, UI_DIM), Node { position_type: PositionType::Absolute, left: px(88), top: px(131), ..default() })).insert(Text::new("km/h"));
            dial.spawn((GearText, words(30.0, AMBER), Node { position_type: PositionType::Absolute, left: px(97), top: px(38), ..default() }));
            // Boost, along the open side of the dial.
            dial.spawn((BoostWord, words(11.0, CYAN), Node { position_type: PositionType::Absolute, left: px(88), top: px(176), ..default() })).insert(Text::new("BOOST"));
            dial.spawn((
                Node { position_type: PositionType::Absolute, left: px(48), top: px(159), width: px(114), height: px(12), padding: UiRect::all(px(2)), border_radius: BorderRadius::all(px(6)), ..default() },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.14)),
            ))
            .with_child((BoostFill, Node { width: percent(0), height: percent(100), border_radius: BorderRadius::all(px(4)), ..default() }, BackgroundColor(CYAN)));
        });

    // The race, top left.
    commands.spawn(corner(Node { left: px(22), top: px(16), flex_direction: FlexDirection::Column, ..default() })).with_children(|column| {
        column.spawn(Node { align_items: AlignItems::End, column_gap: px(8), ..default() }).with_children(|row| {
            row.spawn((PlaceText, words(58.0, Color::WHITE)));
            row.spawn((FieldText, words(20.0, UI_DIM), Node { margin: UiRect::bottom(px(9)), ..default() }));
        });
        for k in 0..6 {
            column.spawn((ListRow(k), Node { padding: UiRect::axes(px(7), px(2)), ..default() }, BackgroundColor(UI_PANEL), Visibility::Hidden)).with_child((ListText(k), words(15.0, UI_DIM)));
        }
    });

    // Lap times, top right.
    commands
        .spawn((corner(Node { right: px(22), top: px(16), padding: UiRect::axes(px(14), px(9)), border_radius: BorderRadius::all(px(8)), ..default() }), BackgroundColor(UI_PANEL)))
        .with_child((TimesText, words(17.0, Color::WHITE), TextLayout::justify(Justify::Right)));

    // The middle: countdown, banner, drift.
    commands
        .spawn(corner(Node { top: percent(17), width: percent(100), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(8), ..default() }))
        .with_children(|middle| {
            middle.spawn((CountImage, ImageNode::new(digits[3].clone()), Node { width: px(100), height: px(140), display: Display::None, ..default() }));
            middle.spawn((BannerText, words(44.0, Color::WHITE), TextLayout::justify(Justify::Center)));
            middle.spawn((DriftText, words(24.0, AMBER), TextLayout::justify(Justify::Center)));
        });

    // The map, bottom left.
    commands
        .spawn((MapPanel, corner(Node { left: px(22), bottom: px(18), width: px(MAP), height: px(MAP), border_radius: BorderRadius::all(px(12)), ..default() }), BackgroundColor(UI_PANEL)))
        .with_child((MapImage, ImageNode::default(), Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() }));
    commands.spawn((Credit, corner(Node { left: px(24), bottom: px(3), display: Display::None, ..default() }))).with_children(|c| {
        c.spawn(words(10.0, UI_DIM)).insert(Text::new("© OpenStreetMap contributors"));
    });
    commands.insert_resource(Digits(digits));
}

/// Where on the map (0 to 1) a place on the ground is.
pub fn on_map(&Chart(low, high): &Chart, at: Vec2) -> Vec2 {
    let size = (high - low).max_element() * 1.16;
    (at - (low + high) / 2.0) / size + 0.5
}

fn map_image(circuit: &Circuit, chart: &Chart) -> Image {
    const SIZE: usize = 340;
    let mut near = vec![f32::MAX; SIZE * SIZE];
    for s in &circuit.samples {
        let c = on_map(chart, s.pos.xz()) * SIZE as f32;
        for y in (c.y as i32 - 7).max(0)..(c.y as i32 + 8).min(SIZE as i32) {
            for x in (c.x as i32 - 7).max(0)..(c.x as i32 + 8).min(SIZE as i32) {
                let i = y as usize * SIZE + x as usize;
                near[i] = near[i].min(c.distance(Vec2::new(x as f32 + 0.5, y as f32 + 0.5)));
            }
        }
    }
    let line = circuit.at_line(0.0);
    let start = on_map(chart, line.pos.xz()) * SIZE as f32;
    let data = near
        .iter()
        .enumerate()
        .flat_map(|(i, d)| {
            let p = Vec2::new((i % SIZE) as f32 + 0.5, (i / SIZE) as f32 + 0.5) - start;
            let (along, across) = (p.dot(line.forward.xz()).abs(), p.dot(line.right.xz()).abs());
            if along < 1.8 && across < 9.0 {
                return [255, 70, 50, 255];
            }
            let white = (3.6 - d).clamp(0.0, 1.0);
            let edge = (6.0 - d).clamp(0.0, 1.0);
            let v = (white * 235.0 + 10.0) as u8;
            [v, v, v, (edge * 235.0) as u8]
        })
        .collect();
    Image::new(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// All that is written over the picture, menus and all, is as large as the
/// window has room for: for a full screen seen from the sofa, or a small one.
fn fit(windows: Query<&Window>, mut scale: ResMut<UiScale>) {
    let Some(window) = windows.iter().next() else { return };
    let fits = (window.width() / 1280.0).min(window.height() / 720.0);
    // In steps, or every size has letters of its own.
    let fits = ((fits * 20.0).round() / 20.0).clamp(0.4, 4.0);
    if scale.0 != fits {
        scale.0 = fits;
    }
}

fn visible(game: Res<Game>, photo: Res<Photo>, mut parts: Query<&mut Visibility, With<Hud>>) {
    let to = if game.mode == Mode::Menu || game.results || photo.on || std::env::var_os("RACING_NO_HUD").is_some() { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut parts {
        v.set_if_neq(to);
    }
}

/// Sets a text only when it says something new, so it isn't laid out again.
fn put(text: &mut Text, words: String) {
    if text.0 != words {
        text.0 = words;
    }
}

fn dial(
    car: Single<(&CarState, &CarSpec), With<Player>>,
    digits: Res<Digits>,
    mut marks: Query<(&Mark, &mut BackgroundColor)>,
    mut speed: Query<(&Digit, &mut ImageNode)>,
    mut gear: Single<&mut Text, With<GearText>>,
) {
    let (state, spec) = *car;
    let share = (state.rpm / spec.redline_rpm).clamp(0.0, 1.0);
    let red = spec.shift_up_rpm / spec.redline_rpm - 0.08;
    for (mark, mut color) in &mut marks {
        let lit = mark.0 <= share;
        let to = match (lit, mark.0 > red) {
            (true, true) => Color::srgb(1.0, 0.18, 0.12),
            (true, false) => Color::srgb(0.95, 0.97, 1.0),
            (false, true) => Color::srgba(1.0, 0.25, 0.2, 0.35),
            (false, false) => Color::srgba(1.0, 1.0, 1.0, 0.20),
        };
        color.set_if_neq(BackgroundColor(to));
    }
    let kmh = (state.speed.abs() * 3.6).round() as u32;
    for (Digit(place), mut image) in &mut speed {
        let unit = [100, 10, 1][*place as usize];
        let to = &digits.0[(kmh / unit % 10) as usize];
        if image.image != *to {
            image.image = to.clone();
        }
        // Leading zeros are only just there.
        let color = if kmh >= unit || unit == 1 { Color::WHITE } else { Color::srgba(1.0, 1.0, 1.0, 0.13) };
        if image.color != color {
            image.color = color;
        }
    }
    put(&mut gear, if state.gear < 0 { "R".into() } else { state.gear.to_string() });
}

fn boost(time: Res<Time<Real>>, car: Single<&CarState, With<Player>>, mut fill: Single<(&mut Node, &mut BackgroundColor), With<BoostFill>>, mut word: Single<(&mut Text, &mut TextColor), With<BoostWord>>) {
    let wide = percent((car.boost * 100.0).round());
    if fill.0.width != wide {
        fill.0.width = wide;
    }
    let blink = (time.elapsed_secs() * 14.0).sin() * 0.5 + 0.5;
    let color = if car.boosting { CYAN.mix(&Color::WHITE, blink) } else { CYAN };
    fill.1.set_if_neq(BackgroundColor(color));
    // Says so when the car in front pulls it along.
    let drafting = car.draft > 0.35;
    put(&mut word.0, if drafting { "DRAFT".into() } else { "BOOST".into() });
    word.1.set_if_neq(TextColor(if drafting { Color::WHITE } else { CYAN }));
}

fn standings(
    race: Res<Race>,
    racers: Query<(&Racer, Has<Player>)>,
    mut place: Single<&mut Text, (With<PlaceText>, Without<FieldText>, Without<ListText>)>,
    mut field: Single<&mut Text, (With<FieldText>, Without<ListText>)>,
    mut list: Query<(&ListText, &mut Text, &mut TextColor)>,
    mut rows: Query<(&ListRow, &mut Visibility)>,
    circuit: Option<Res<Circuit>>,
) {
    let length = circuit.map_or(1.0, |c| c.length);
    let mut order: Vec<_> = racers.iter().collect();
    order.sort_by_key(|(r, _)| r.place);
    let me = order.iter().find(|(_, you)| *you).map(|(r, _)| *r);
    if let (Some(me), true) = (me, race.phase != Phase::Off) {
        put(&mut place, me.place.max(1).to_string());
        let lap = ((me.progress / length).max(0.0) as u32 + 1).min(race.laps);
        put(&mut field, format!("/ {}\nLap {lap} / {}", order.len(), race.laps));
    } else {
        put(&mut place, String::new());
        put(&mut field, String::new());
    }
    for (ListRow(k), mut shown) in &mut rows {
        shown.set_if_neq(if *k < order.len() { Visibility::Inherited } else { Visibility::Hidden });
    }
    for (ListText(k), mut text, mut color) in &mut list {
        let Some((racer, you)) = order.get(*k) else {
            put(&mut text, String::new());
            continue;
        };
        // How far ahead of or behind the player, m.
        let gap = me.filter(|_| !you).map_or(String::new(), |me| format!("{:+.0} m", racer.progress - me.progress));
        put(&mut text, format!("{} {:<6}{gap:>8}", racer.place, racer.name));
        color.set_if_neq(TextColor(if *you { AMBER } else { UI_DIM }));
    }
}

fn times(car: Single<&LapTimer, With<Player>>, bot: Res<Bot>, tape: Res<Tape>, race: Res<Race>, drifts: Res<Drifts>, ghosts: Option<Res<Ghosts>>, notes: Res<Notes>, level: Option<Res<Level>>, mut text: Single<&mut Text, With<TimesText>>) {
    let timer = *car;
    let mut lines = Vec::new();
    if level.is_some_and(|l| !l.is_track()) {
        lines.extend(notes.0.iter().cloned());
    } else if timer.at.is_some() {
        if race.phase == Phase::Off {
            lines.push(format!("lap {}   {}", timer.laps + 1, timer.running().map_or("-:--.---".into(), clock)));
            if let Some(gap) = ghosts.and_then(|g| g.gap).filter(|_| timer.running().is_some_and(|t| t > 1.0)) {
                lines.push(format!("ghost     {gap:+.2}"));
            }
        } else {
            lines.push(format!("{}   {}", race.round().map_or("race".into(), |k| format!("cup {}/{}", k + 1, TRACKS.len())), clock(race.clock)));
        }
        if let Some(last) = timer.last {
            lines.push(format!("last   {}", clock(last)));
        }
        if let Some(best) = timer.best {
            lines.push(format!("best   {}", clock(best)));
        }
        // A sector's time and the change on the best, for 3 s after its line.
        if let Some((k, time, delta, at)) = timer.split
            && timer.now - at < 3.0
        {
            let delta = delta.map_or(String::new(), |d| format!(" {d:+.2}"));
            lines.push(format!("sector {}  {time:.2}{delta}", k + 1));
        }
    } else {
        lines.push("proving ground".into());
    }
    if drifts.total > 0.0 {
        lines.push(format!("drift  {:.0}", drifts.total));
    }
    if bot.0 && race.phase != Phase::Finished && std::env::var_os("RACING_DRIVE").is_none() {
        lines.push("bot driving (B)".into());
    }
    if tape.recording.is_some() {
        lines.push("recording (F5 to stop)".into());
    }
    if let Some((recording, step)) = &tape.playing {
        lines.push(format!("replay {:.1} / {:.1} s", *step as f64 / recording.hz, recording.steps as f64 / recording.hz));
    }
    put(&mut text, lines.join("\n"));
}

fn middle(
    race: Res<Race>,
    says: Res<Banner>,
    drifts: Res<Drifts>,
    digits: Res<Digits>,
    circuit: Option<Res<Circuit>>,
    car: Single<(&Transform, &CarState, &LapTimer), With<Player>>,
    time: Res<Time>,
    mut count: Single<(&mut ImageNode, &mut Node), With<CountImage>>,
    mut banner: Single<(&mut Text, &mut TextColor, &mut TextFont), (With<BannerText>, Without<DriftText>)>,
    mut drift: Single<&mut Text, With<DriftText>>,
    mut wrong: Local<f32>,
) {
    let left = if let Phase::Countdown(left) = race.phase { left } else { 0.0 };
    let show = left > 0.0 && left <= 3.0;
    let display = if show { Display::Flex } else { Display::None };
    if count.1.display != display {
        count.1.display = display;
    }
    if show {
        count.0.image = digits.0[left.ceil() as usize].clone();
        // Each number comes in and fades.
        count.0.color = Color::srgba(1.0, 0.85, 0.3, (left.fract() * 2.2).min(1.0));
    }
    let (transform, state, timer) = *car;
    let backwards = timer.at.zip(circuit).is_some_and(|(i, circuit)| (transform.rotation * Vec3::NEG_Z).dot(circuit.samples[i].forward) < -0.3) && state.speed > 3.0;
    *wrong = if backwards { *wrong + time.delta_secs() } else { 0.0 };
    let (words, color) = if says.left > 0.0 {
        (says.text.clone(), says.color.with_alpha((says.left * 3.0).min(1.0)))
    } else if *wrong > 1.0 {
        ("WRONG WAY".into(), Color::srgb(1.0, 0.3, 0.25))
    } else {
        (String::new(), Color::WHITE)
    };
    // A sentence is written smaller than a shout, clear of the corners.
    let size = FontSize::Px(if words.lines().any(|l| l.chars().count() > 24) { 24.0 } else { 44.0 });
    if banner.2.font_size != size {
        banner.2.font_size = size;
    }
    put(&mut banner.0, words);
    banner.1.set_if_neq(TextColor(color));
    let line = if drifts.points > 60.0 {
        let factor = drifts.factor();
        let times = if factor > 1.0 { format!("  x{factor:.1}") } else { String::new() };
        let slip = state.body_slip.abs().to_degrees();
        let angle = if slip > 5.0 { format!("\n{slip:.0} deg") } else { String::new() };
        format!("{:.0}{times}{angle}", drifts.points)
    } else {
        String::new()
    };
    put(&mut drift, line);
}

/// A dot for every car, the player's on top.
fn map(
    mut commands: Commands,
    chart: Res<Chart>,
    level: Res<Level>,
    others: Query<(Entity, &Transform, &OnMap), Without<CarState>>,
    panel: Single<Entity, With<MapPanel>>,
    cars: Query<(Entity, &Transform, Option<&Livery>, Has<Player>, Has<Ghost>), With<CarState>>,
    mut dots: Query<(Entity, &Dot, &mut Node, &mut BackgroundColor)>,
) {
    let mut seen = Vec::new();
    for (entity, Dot(car), mut node, mut color) in &mut dots {
        if let Ok((_, transform, shown)) = others.get(*car) {
            seen.push(*car);
            let at = on_map(&chart, transform.translation.xz()).clamp(Vec2::ZERO, Vec2::ONE) * MAP - 6.0;
            (node.left, node.top) = (px(at.x), px(at.y));
            color.set_if_neq(BackgroundColor(shown.0));
            continue;
        }
        // On the map of a country a car is no place.
        let Some((_, transform, livery, you, _)) = cars.get(*car).ok().filter(|_| *level != Level::Autobahn) else {
            commands.entity(entity).despawn();
            continue;
        };
        seen.push(*car);
        let size = if you { 13.0 } else { 10.0 };
        let at = on_map(&chart, transform.translation.xz()).clamp(Vec2::ZERO, Vec2::ONE) * MAP - size / 2.0;
        (node.left, node.top) = (px(at.x), px(at.y));
        if let Some(livery) = livery {
            // Dark paints would vanish on the map.
            let c = livery.paint.to_srgba();
            let lift = (0.55 - c.red.max(c.green).max(c.blue)).max(0.0);
            color.set_if_neq(BackgroundColor(Color::srgb(c.red + lift, c.green + lift, c.blue + lift)));
        }
    }
    let others = others.iter().map(|(e, ..)| (e, false, false));
    for (car, you, ghost) in cars.iter().filter(|_| *level != Level::Autobahn).map(|(e, _, _, you, ghost)| (e, you, ghost)).chain(others) {
        if seen.contains(&car) {
            continue;
        }
        let size = if you { 13.0 } else { 10.0 };
        let dot = commands
            .spawn((
                Dot(car),
                Node { position_type: PositionType::Absolute, width: px(size), height: px(size), border: UiRect::all(px(2)), border_radius: BorderRadius::MAX, ..default() },
                BorderColor::all(if you { Color::WHITE } else if ghost { CYAN } else { Color::BLACK }),
                BackgroundColor(UI_RED),
                ZIndex(if you { 2 } else { 1 }),
            ))
            .id();
        commands.entity(*panel).add_child(dot);
    }
}
