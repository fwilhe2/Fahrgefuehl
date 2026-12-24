//! Car football: a hall with walls that curve up out of the floor, a big
//! ball, two goals, two against two. The car jumps and dashes here (see
//! `stunts`), and the camera can keep the ball in sight.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use avian3d::prelude::*;
use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    bodywork::Livery,
    car::{CarInput, CarSpec, CarState, Layer, car_bundle, drive, reset_cars},
    circuit::{LapTimer, clock, steer_to},
    controls::{Bot, Player},
    game::{Banner, Game, Mode},
    hud::{Hud, Notes, OnMap},
    letters,
    level::{self, Build, Level, Part},
    particles::Particles,
    race::{Race, Skill},
    roadside,
    shapes::{Shape, srgb},
    sound::Booms,
    stunts::{self, Pad, PadLook},
    track::Piece,
};

/// The field, half its width (x) and length (z), m.
pub const HALF: Vec2 = Vec2::new(55.0, 80.0);
pub const PAD: (Vec2, Vec2) = (Vec2::new(-125.0, -150.0), Vec2::new(125.0, 150.0));
pub const START: Transform = Transform::from_xyz(0.0, 0.8, 42.0);
/// Its rounded corners, the curve at the foot of the walls, and how high
/// they are.
const CORNER: f32 = 22.0;
const CURVE: f32 = 7.0;
const HIGH: f32 = 19.0;
/// The goals: half their width, height and depth.
const GOAL: Vec3 = Vec3::new(13.0, 8.0, 9.0);
const BALL: f32 = 2.2;
/// How long a match and the countdown before a kick-off are, s.
const MATCH: f32 = 180.0;
const KICKOFF: f32 = 3.0;

const TEAMS: [(&str, Vec3); 2] = [("BLUE", Vec3::new(0.05, 0.22, 0.80)), ("ORANGE", Vec3::new(0.95, 0.30, 0.02))];

#[derive(Component)]
pub struct Ball {
    /// Until a car can kick it again, s.
    wait: f32,
}

/// The ring on the floor under the ball.
#[derive(Component)]
struct Under;

/// A computer's car: its team, and where it lines up.
#[derive(Component)]
pub struct Striker {
    team: usize,
    home: Transform,
    stuck: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Kickoff(f32),
    Play,
    /// Scored, and for how long yet everybody is glad about it.
    Goal(f32),
    Over(f32),
}

#[derive(Resource)]
struct Match {
    score: [u32; 2],
    clock: f32,
    phase: Phase,
}

impl Default for Match {
    fn default() -> Self {
        Self { score: [0, 0], clock: MATCH, phase: Phase::Kickoff(KICKOFF) }
    }
}

#[derive(Component)]
struct ScoreText;

pub struct StadiumPlugin;

impl Plugin for StadiumPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Match>()
            .add_systems(Build, (|mut commands: Commands, player: Query<&CarSpec, With<Player>>| {
                let spec = player.iter().next().cloned().unwrap_or_default();
                spawn(&mut commands, &spec);
            }, looks).run_if(level::at(Level::Stadium)))
            .add_systems(
                FixedUpdate,
                (strikers, referee, kick).chain().after(crate::circuit::bot_drives).before(reset_cars).before(stunts::jump).before(drive).run_if(level::at(Level::Stadium)),
            )
            .add_systems(Update, (show, under).run_if(level::at(Level::Stadium).and_then(resource_exists::<Game>)));
    }
}

/// A flat face looking toward `to`.
fn face(shape: &mut Shape, corners: [Vec3; 4], to: Vec3, color: Vec3) {
    let middle = corners.iter().sum::<Vec3>() / 4.0;
    let normal = (corners[2] - corners[0]).cross(corners[3] - corners[1]);
    let [a, b, c, d] = corners;
    shape.quad(if normal.dot(to - middle) > 0.0 { [a, b, c, d] } else { [d, c, b, a] }, color);
}

/// The walls: the curve at their foot, the upright part above, and the
/// goals' insides.
fn walls() -> [Shape; 3] {
    const ROUND: usize = 10;
    const RISE: usize = 9;
    let [mut foot, mut upper, mut goals] = [(); 3].map(|_| Shape::default());
    // Round the right half, from goal to goal: points of the wall and which
    // way is out.
    let inner = HALF - CORNER;
    let mut line = vec![(Vec2::new(GOAL.x, -HALF.y), Vec2::NEG_Y)];
    for end in [-1.0f32, 1.0] {
        for k in 0..=ROUND {
            let a = FRAC_PI_2 * k as f32 / ROUND as f32;
            let a = if end < 0.0 { a - FRAC_PI_2 } else { a };
            let out = Vec2::new(a.cos(), a.sin());
            line.push((Vec2::new(inner.x, end * inner.y) + out * CORNER, out));
        }
    }
    line.push((Vec2::new(GOAL.x, HALF.y), Vec2::Y));
    let rise = |k: usize| {
        let a = FRAC_PI_2 * k as f32 / RISE as f32;
        (CURVE * (1.0 - a.sin()), CURVE * (1.0 - a.cos()))
    };
    let color = |z: f32| if z > 0.0 { TEAMS[0].1 } else { TEAMS[1].1 };
    let middle = Vec3::Y * 9.0;
    for side in [-1.0f32, 1.0] {
        let point = |(at, out): (Vec2, Vec2), inset: f32, y: f32| {
            let p = at - out * inset;
            Vec3::new(p.x * side, y, p.y)
        };
        for pair in line.windows(2) {
            for k in 0..RISE {
                let ((i0, y0), (i1, y1)) = (rise(k), rise(k + 1));
                let corners = [point(pair[0], i0, y0), point(pair[1], i0, y0), point(pair[1], i1, y1), point(pair[0], i1, y1)];
                let z = (pair[0].0.y + pair[1].0.y) / 2.0;
                let tint = if z.abs() < 1.0 { Vec3::splat(0.10) } else { color(z) * 0.35 };
                face(&mut foot, corners, middle, srgb(0.24, 0.26, 0.31).lerp(tint, 0.25 + 0.6 * k as f32 / RISE as f32));
            }
            let corners = [point(pair[0], 0.0, CURVE), point(pair[1], 0.0, CURVE), point(pair[1], 0.0, HIGH), point(pair[0], 0.0, HIGH)];
            face(&mut upper, corners, middle, Vec3::new(0.55, 0.70, 0.90));
        }
        // Where the curve ends at a goal, its cut face.
        for end in [-1.0f32, 1.0] {
            let post = (Vec2::new(GOAL.x, end * HALF.y), Vec2::Y * end);
            let corner = point(post, 0.0, 0.0);
            for k in 0..RISE {
                let ((i0, y0), (i1, y1)) = (rise(k), rise(k + 1));
                face(&mut foot, [corner, point(post, i0, y0), point(post, i1, y1), corner], Vec3::new(0.0, 2.0, corner.z), color(end) * 0.6);
            }
            // The goal's side.
            let p = |y: f32, deep: f32| Vec3::new(side * GOAL.x, y, end * (HALF.y + deep));
            face(&mut goals, [p(0.0, 0.0), p(0.0, GOAL.z), p(GOAL.y, GOAL.z), p(GOAL.y, 0.0)], Vec3::new(0.0, 2.0, end * HALF.y), color(end));
        }
    }
    for end in [-1.0f32, 1.0] {
        let p = |x: f32, y: f32, deep: f32| Vec3::new(x * GOAL.x, y, end * (HALF.y + deep));
        let to = Vec3::new(0.0, 2.0, end * HALF.y);
        face(&mut goals, [p(-1.0, 0.0, GOAL.z), p(1.0, 0.0, GOAL.z), p(1.0, GOAL.y, GOAL.z), p(-1.0, GOAL.y, GOAL.z)], to, color(end));
        face(&mut goals, [p(-1.0, GOAL.y, 0.0), p(1.0, GOAL.y, 0.0), p(1.0, GOAL.y, GOAL.z), p(-1.0, GOAL.y, GOAL.z)], to, color(end));
        face(&mut upper, [p(-1.0, GOAL.y, 0.0), p(1.0, GOAL.y, 0.0), p(1.0, HIGH, 0.0), p(-1.0, HIGH, 0.0)], middle, Vec3::new(0.55, 0.70, 0.90));
    }
    [foot, upper, goals]
}

/// The hall, the ball and the other cars: everything that collides.
fn spawn(commands: &mut Commands, spec: &CarSpec) {
    commands.insert_resource(Match::default());
    let (mut corners, mut faces) = (Vec::new(), Vec::new());
    for shape in walls() {
        let first = corners.len() as u32;
        corners.extend(shape.positions.iter().map(|p| Vec3::from_array(*p)));
        // The cut faces are triangles with a corner twice.
        faces.extend(shape.indices.chunks(3).map(|t| [t[0] + first, t[1] + first, t[2] + first]).filter(|t| {
            let p = t.map(|i| corners[i as usize]);
            (p[1] - p[0]).cross(p[2] - p[0]).length_squared() > 1e-8
        }));
    }
    let fixed = |collider: Collider| (RigidBody::Static, collider, CollisionLayers::new(Layer::Static, LayerMask::ALL), Friction::new(0.05), Restitution::new(0.6));
    commands.spawn((Name::new("Hall"), fixed(Collider::trimesh_with_config(corners, faces, TrimeshFlags::FIX_INTERNAL_EDGES)), Transform::default()));
    commands.spawn((Name::new("Ceiling"), fixed(Collider::cuboid(2.0 * HALF.x, 1.0, 2.0 * HALF.y)), Transform::from_xyz(0.0, HIGH + 0.5, 0.0)));

    commands.spawn((
        Name::new("Ball"),
        Ball { wait: 0.0 },
        OnMap(Color::WHITE),
        Piece::Ball { radius: BALL, color: Color::srgb(0.10, 0.12, 0.16) },
        RigidBody::Dynamic,
        Collider::sphere(BALL),
        Mass(60.0),
        CollisionLayers::new(Layer::Prop, LayerMask::ALL),
        (Restitution::new(0.72).with_combine_rule(CoefficientCombine::Max), Friction::new(0.4), LinearDamping(0.12), AngularDamping(0.5), GravityScale(0.8), SleepingDisabled),
        Transform::from_xyz(0.0, BALL + 0.05, 0.0),
    ));
    let turned = Quat::from_rotation_y(PI);
    let homes = [
        (0, Transform::from_xyz(20.0, 0.8, 58.0)),
        (1, Transform::from_xyz(0.0, 0.8, -42.0).with_rotation(turned)),
        (1, Transform::from_xyz(-20.0, 0.8, -58.0).with_rotation(turned)),
    ];
    for (team, home) in homes {
        let c = TEAMS[team].1;
        commands.spawn((
            car_bundle(spec.clone(), home),
            LapTimer::default(),
            Striker { team, home, stuck: 0.0 },
            Livery { paint: Color::linear_rgb(c.x, c.y, c.z), stripes: Some(Color::srgb(0.92, 0.92, 0.9)), ghost: false },
        ));
    }
}

/// The lamps on the four masts.
pub fn mast_heads() -> impl Iterator<Item = Vec3> {
    [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)].into_iter().map(|(side, end)| Vec3::new(side * (HALF.x + 10.0), 34.0, end * (HALF.y + 2.0)))
}

/// Everything there is only to look at.
fn looks(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let plain = materials.add(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.3, ..default() });
    let glass = materials.add(StandardMaterial { base_color: Color::srgba(0.7, 0.85, 1.0, 0.10), perceptual_roughness: 0.1, alpha_mode: AlphaMode::Blend, ..default() });
    let net = materials.add(StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, 0.30), perceptual_roughness: 0.6, alpha_mode: AlphaMode::Blend, ..default() });
    let glow = materials.add(StandardMaterial { emissive: LinearRgba::rgb(9.0, 8.8, 8.2), ..default() });
    let [foot, upper, goals] = walls();
    let mut put = |commands: &mut Commands, name: &'static str, shape: Shape, material: &Handle<StandardMaterial>| {
        commands.spawn((Name::new(name), Mesh3d(meshes.add(shape.mesh())), MeshMaterial3d(material.clone()), Transform::default())).id()
    };
    put(&mut commands, "Walls", foot, &plain);
    for (name, shape, material) in [("Glass", upper, &glass), ("Nets", goals, &net)] {
        let id = put(&mut commands, name, shape, material);
        commands.entity(id).insert(NotShadowCaster);
    }

    // The floor: mown stripes, lines, and the goals' floors in their colours.
    let mut floor = Shape::default();
    let up = Vec3::Y * 50.0;
    let wide = |z: f32| {
        let past = z.abs() - (HALF.y - CORNER);
        HALF.x - CORNER + if past <= 0.0 { CORNER } else { (CORNER * CORNER - past * past).max(0.0).sqrt() }
    };
    const STRIPES: i32 = 32;
    for k in 0..STRIPES {
        let (z0, z1) = (-HALF.y + 5.0 * k as f32, -HALF.y + 5.0 * (k + 1) as f32);
        let green = if (k / 2) % 2 == 0 { srgb(0.20, 0.42, 0.17) } else { srgb(0.25, 0.49, 0.21) };
        let p = |s: f32, z: f32| Vec3::new(s * wide(z), 0.02, z);
        face(&mut floor, [p(-1.0, z0), p(1.0, z0), p(1.0, z1), p(-1.0, z1)], up, green);
    }
    let line = |floor: &mut Shape, x0: f32, z0: f32, x1: f32, z1: f32, color: Vec3| {
        let (a, b) = (Vec3::new(x0, 0.035, z0), Vec3::new(x1, 0.035, z1));
        let across = (b - a).normalize().cross(Vec3::Y) * 0.18;
        face(floor, [a - across, b - across, b + across, a + across], up, color);
    };
    let white = srgb(0.93, 0.93, 0.90);
    line(&mut floor, -HALF.x + CURVE, 0.0, HALF.x - CURVE, 0.0, white);
    for k in 0..48 {
        let p = |k: i32| Vec2::from_angle(TAU * k as f32 / 48.0) * 12.0;
        line(&mut floor, p(k).x, p(k).y, p(k + 1).x, p(k + 1).y, white);
    }
    for (end, team) in [(1.0f32, 0), (-1.0, 1)] {
        let color = TEAMS[team].1 * 1.2;
        let (near, far, half) = (end * HALF.y, end * (HALF.y - 24.0), 24.0);
        line(&mut floor, -half, far, half, far, white);
        line(&mut floor, -half, far, -half, near - end * CURVE, white);
        line(&mut floor, half, far, half, near - end * CURVE, white);
        line(&mut floor, -GOAL.x, near, GOAL.x, near, color);
        let p = |x: f32, deep: f32| Vec3::new(x * GOAL.x, 0.025, end * (HALF.y + deep));
        face(&mut floor, [p(-1.0, 0.0), p(1.0, 0.0), p(1.0, GOAL.z), p(-1.0, GOAL.z)], up, TEAMS[team].1 * 0.4);
    }
    let floor = put(&mut commands, "Field", floor, &plain);
    commands.entity(floor).insert(NotShadowCaster);

    // Frames of the goals, the rail along the walls, posts, stands, masts.
    let mut frame = Shape::default();
    let mut lamps = Shape::default();
    let steel = srgb(0.30, 0.32, 0.36);
    for (end, team) in [(1.0f32, 0), (-1.0, 1)] {
        let color = TEAMS[team].1;
        let z = end * (HALF.y + 0.25);
        for side in [-1.0f32, 1.0] {
            frame.cuboid(Transform::from_xyz(side * (GOAL.x + 0.25), GOAL.y / 2.0, z), Vec3::new(0.5, GOAL.y, 0.5), white);
        }
        frame.cuboid(Transform::from_xyz(0.0, GOAL.y + 0.25, z), Vec3::new(2.0 * GOAL.x + 1.0, 0.5, 0.5), white);
        let board = Transform::from_xyz(0.0, HIGH + 2.4, end * (HALF.y + 1.0)).with_rotation(Quat::from_rotation_y(if end > 0.0 { PI } else { 0.0 }));
        for side in [-16.0, 16.0] {
            frame.cuboid(Transform::from_xyz(side, HIGH / 2.0 + 1.2, end * (HALF.y + 1.5)), Vec3::new(0.6, HIGH + 2.4, 0.6), steel);
        }
        frame.cuboid(board, Vec3::new(38.0, 4.2, 0.4), srgb(0.05, 0.06, 0.08));
        frame.text(board * Transform::from_xyz(0.0, 0.0, 0.25), if team == 0 { "FAHRGEFÜHL" } else { "ANPFIFF" }, 2.6, color * 1.4 + 0.1);
    }
    for side in [-1.0f32, 1.0] {
        for k in 0..9 {
            let z = (k as f32 - 4.0) * 14.0;
            frame.cuboid(Transform::from_xyz(side * (HALF.x + 0.2), HIGH / 2.0, z), Vec3::new(0.3, HIGH, 0.3), steel);
        }
        frame.cuboid(Transform::from_xyz(side * (HALF.x + 0.2), HIGH, 0.0), Vec3::new(0.4, 0.4, 116.0), steel);
        for k in 0..2 {
            let mut stand = Shape::default();
            let at = Transform::from_xyz(side * (HALF.x + 5.0), 0.0, (k as f32 - 0.5) * 60.0).with_rotation(Quat::from_rotation_y(if side > 0.0 { 0.0 } else { PI }));
            roadside::stand(&mut stand, at, 56.0, 900 + k + 10 * (side > 0.0) as u32);
            put(&mut commands, "Stand", stand, &plain);
        }
        for end in [-1.0f32, 1.0] {
            let at = Vec3::new(side * (HALF.x + 10.0), 0.0, end * (HALF.y + 2.0));
            frame.round(Transform::from_translation(at), 0.7, 0.4, 34.0, 10, steel);
            let head = Transform::from_translation(at + Vec3::Y * 34.0).looking_at(Vec3::ZERO, Vec3::Y);
            frame.cuboid(head, Vec3::new(8.0, 5.0, 0.5), steel * 0.6);
            for i in 0..4 {
                for j in 0..3 {
                    lamps.cuboid(head * Transform::from_xyz((i as f32 - 1.5) * 1.9, (j as f32 - 1.0) * 1.5, -0.3), Vec3::new(1.4, 1.0, 0.1), Vec3::ONE);
                }
            }
        }
    }
    put(&mut commands, "Frame", frame, &plain);
    put(&mut commands, "Lamps", lamps, &glow);

    // Under the ball, to see where it will come down.
    let mut ring = Shape::default();
    for k in 0..36 {
        let p = |k: i32, r: f32| {
            let v = Vec2::from_angle(TAU * k as f32 / 36.0) * r;
            Vec3::new(v.x, 0.0, v.y)
        };
        face(&mut ring, [p(k, 1.7), p(k + 1, 1.7), p(k + 1, 2.1), p(k, 2.1)], up, Vec3::ONE);
    }
    let ring = put(&mut commands, "Under the ball", ring, &glow);
    commands.entity(ring).insert((Under, NotShadowCaster));

    let pads = PadLook::new(&mut materials);
    for (x, z) in [(40.0, 0.0), (-40.0, 0.0), (36.0, 58.0), (-36.0, 58.0), (36.0, -58.0), (-36.0, -58.0)] {
        pads.lay(&mut commands, &mut meshes, Pad::Charge(1.0, 9.0), Transform::from_xyz(x, 0.03, z), 2.6);
    }
    for (x, z) in [(0.0, 24.0), (0.0, -24.0), (22.0, 34.0), (-22.0, 34.0), (22.0, -34.0), (-22.0, -34.0), (20.0, 0.0), (-20.0, 0.0), (0.0, 62.0), (0.0, -62.0)] {
        pads.lay(&mut commands, &mut meshes, Pad::Charge(0.2, 4.0), Transform::from_xyz(x, 0.03, z), 2.0);
    }

    commands
        .spawn((Part, Hud, Visibility::default(), Node { position_type: PositionType::Absolute, top: px(12), width: percent(100), justify_content: JustifyContent::Center, ..default() }))
        .with_children(|top| {
            top.spawn((Node { padding: UiRect::axes(px(18), px(5)), border_radius: BorderRadius::all(px(8)), ..default() }, BackgroundColor(crate::hud::UI_PANEL)))
                .with_child((ScoreText, Text::new(""), TextFont { font_size: FontSize::Px(30.0), ..default() }, TextColor(Color::WHITE)));
        });
}

/// The field for the map.
pub fn map_image() -> Image {
    // The letters' dots, made into a picture of the pitch.
    letters::picture(340, |p| {
        let size = 2.0 * HALF.max_element() * 1.16;
        let at = (p - 0.5) * size;
        let d = at.abs() - (HALF - CORNER);
        let edge = d.max(Vec2::ZERO).length() + d.max_element().min(0.0) - CORNER;
        let goal = at.x.abs() < GOAL.x && (at.y.abs() - HALF.y).abs() < 2.5;
        if goal {
            let c = TEAMS[(at.y < 0.0) as usize].1;
            return [c.x.sqrt(), c.y.sqrt(), c.z.sqrt(), 1.0];
        }
        let line = edge.abs() < 1.0 || (edge < 0.0 && at.y.abs() < 0.5) || (at.length() - 12.0).abs() < 0.5;
        [1.0, 1.0, 1.0, if line { 0.9 } else if edge < 0.0 { 0.08 } else { 0.0 }]
    })
}

fn show(game: Res<Game>, play: Res<Match>, mut text: Single<&mut Text, With<ScoreText>>, mut notes: ResMut<Notes>) {
    let time = clock(play.clock.max(0.0));
    let time = time.split('.').next().unwrap_or("");
    let words = format!("BLUE  {} : {}  ORANGE     {}", play.score[0], play.score[1], if play.clock > 0.0 { time } else { "golden goal" });
    if text.0 != words {
        text.0 = words;
    }
    if game.mode == Mode::Stadium && notes.0.len() != 3 {
        notes.0 = vec!["score in the ORANGE goal".into(), "F jump, twice: dash".into(), "V ball camera".into()];
    }
}

fn under(ball: Single<&Transform, (With<Ball>, Without<Under>)>, mut ring: Single<&mut Transform, With<Under>>) {
    ring.translation = ball.translation.with_y(0.05);
}

/// Counts down, watches the goals and the clock.
fn referee(
    time: Res<Time>,
    mut play: ResMut<Match>,
    game: Option<ResMut<Game>>,
    banner: Option<ResMut<Banner>>,
    particles: Option<ResMut<Particles>>,
    booms: Option<ResMut<Booms>>,
    ball: Single<(&mut Position, &mut LinearVelocity, &mut AngularVelocity), (With<Ball>, Without<CarState>)>,
    mut cars: Query<(&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut CarInput, &mut CarState, Option<&Striker>, Has<Player>)>,
) {
    let dt = time.delta_secs();
    let (mut at, mut velocity, mut spin) = ball.into_inner();
    // Behind the menu nobody plays.
    if game.as_ref().is_some_and(|g| g.mode != Mode::Stadium) {
        for (.., mut input, _, striker, _) in &mut cars {
            if striker.is_some() {
                *input = CarInput { handbrake: 1.0, ..default() };
            }
        }
        return;
    }
    let say = |words: String, color: Vec3, seconds: f32| {
        if let Some(mut banner) = banner {
            banner.say(words, Color::srgb(color.x, color.y, color.z), seconds);
        }
    };
    match play.phase {
        Phase::Kickoff(left) => {
            let left = left - dt;
            at.0 = Vec3::Y * (BALL + 0.05);
            (velocity.0, spin.0) = (Vec3::ZERO, Vec3::ZERO);
            for (_, _, mut v, _, mut input, ..) in &mut cars {
                *input = CarInput { throttle: input.throttle, ..default() };
                (v.0.x, v.0.z) = (0.0, 0.0);
            }
            if left <= 0.0 {
                play.phase = Phase::Play;
                say("GO!".into(), Vec3::new(0.45, 1.0, 0.5), 0.8);
            } else {
                if (left * 2.0).fract() < 2.0 * dt {
                    say(format!("{}", left.ceil()), Vec3::new(1.0, 0.85, 0.3), 0.55);
                }
                play.phase = Phase::Kickoff(left);
            }
        }
        Phase::Play => {
            // Nothing leaves the hall, whatever happens.
            if at.0.x.abs() > HALF.x + 3.0 || !(-1.0..HIGH + 3.0).contains(&at.0.y) || at.0.z.abs() > HALF.y + GOAL.z + 3.0 {
                at.0 = Vec3::Y * 6.0;
                velocity.0 = Vec3::ZERO;
            }
            velocity.0 = velocity.0.clamp_length_max(62.0);
            let before = play.clock;
            play.clock -= dt;
            if at.0.z.abs() > HALF.y + 0.6 * BALL {
                let team = if at.0.z < 0.0 { 0 } else { 1 };
                play.score[team] += 1;
                play.phase = Phase::Goal(3.0);
                let (name, color) = TEAMS[team];
                say(format!("GOAL!  {name}"), color * 0.6 + 0.4, 2.8);
                if let Some(mut particles) = particles {
                    particles.burst(at.0, color + 0.05);
                }
                if let Some(mut booms) = booms {
                    booms.bang(1.0);
                }
                // The bang throws everyone near off their wheels.
                for (pos, _, mut v, _, _, mut state, ..) in &mut cars {
                    let away = pos.0 - at.0;
                    let push = 26.0 * (1.0 - away.length() / 40.0).max(0.0);
                    v.0 += (away.normalize_or(Vec3::Y) + Vec3::Y * 0.6) * push;
                    if push > 4.0 {
                        (state.thump, state.thumps) = (6.0, state.thumps + 1);
                    }
                }
                at.0.y = -30.0;
                velocity.0 = Vec3::ZERO;
            } else if play.clock <= 0.0 {
                if play.score[0] != play.score[1] {
                    play.phase = Phase::Over(2.5);
                    say("FULL TIME".into(), Vec3::ONE, 2.4);
                } else if before > 0.0 {
                    say("GOLDEN GOAL".into(), Vec3::new(1.0, 0.8, 0.25), 2.0);
                }
            }
        }
        Phase::Goal(left) => {
            // Away until the next kick-off.
            (at.0, velocity.0) = (Vec3::new(0.0, -30.0, 0.0), Vec3::ZERO);
            play.phase = Phase::Goal(left - dt);
            if left <= 0.0 {
                if play.clock <= 0.0 {
                    play.phase = Phase::Over(0.5);
                    return;
                }
                play.phase = Phase::Kickoff(KICKOFF);
                for (mut pos, mut rot, mut v, mut w, _, mut state, striker, _) in &mut cars {
                    let home = striker.map_or(START, |s| s.home);
                    (pos.0, rot.0, v.0, w.0) = (home.translation, home.rotation, Vec3::ZERO, Vec3::ZERO);
                    let boost = state.boost.max(0.34);
                    *state = CarState::default();
                    state.boost = boost;
                }
            }
        }
        Phase::Over(left) => {
            velocity.0 *= 0.98;
            for (.., mut input, _, _, _) in &mut cars {
                *input = CarInput { handbrake: 1.0, ..default() };
            }
            play.phase = Phase::Over(left - dt);
            if left <= 0.0
                && let Some(mut game) = game
                && !game.results
            {
                let [us, them] = play.score;
                game.headline = format!("{}  {us} : {them}", if us > them { "You win!" } else { "You lose" });
                game.results = true;
            }
        }
    }
}

/// A car hitting the ball sends it off harder than physics alone would,
/// and a little upward.
fn kick(time: Res<Time>, collisions: Collisions, ball: Single<(Entity, &mut Ball, &Position, &mut LinearVelocity), Without<CarState>>, mut cars: Query<(&Position, &LinearVelocity, &mut CarState)>) {
    let (entity, mut ball, at, mut velocity) = ball.into_inner();
    ball.wait -= time.delta_secs();
    if ball.wait > 0.0 {
        return;
    }
    for pair in collisions.collisions_with(entity).filter(|p| p.is_touching()) {
        let other = if pair.collider1 == entity { pair.collider2 } else { pair.collider1 };
        let Ok((pos, v, mut state)) = cars.get_mut(other) else { continue };
        let to = at.0 - pos.0;
        let way = Vec3::new(to.x, 0.35 * to.y.max(0.0) + 0.35, to.z).normalize_or(Vec3::Y);
        // The speed the car came with: the solver has taken some already.
        let hard = (v.0 - velocity.0).length().max(v.0.dot(way).max(0.0) * 0.5);
        velocity.0 += way * (1.0 + 0.55 * hard).min(34.0);
        (state.thump, state.thumps) = (1.5 + 0.2 * hard, state.thumps + 1);
        ball.wait = 0.15;
        break;
    }
}

/// Drives the computer's cars, and the player's when the bot has it.
fn strikers(
    time: Res<Time>,
    play: Res<Match>,
    race: Res<Race>,
    bot: Option<Res<Bot>>,
    ball: Single<(&Position, &LinearVelocity), (With<Ball>, Without<CarState>)>,
    mut cars: Query<(Entity, &CarSpec, &CarState, &Position, &Rotation, &mut LinearVelocity, &mut CarInput, Option<&mut Striker>)>,
) {
    let dt = time.delta_secs();
    let (ball, going) = (ball.0.0, ball.1.0);
    let team = |s: Option<&Striker>| s.map_or(0, |s| s.team);
    // Who is nearest the ball, of each team: they go for it.
    let mut first: [Option<(f32, Entity)>; 2] = [None; 2];
    for (entity, _, _, pos, _, _, _, striker) in &cars {
        // Better placed between the ball and the own goal.
        let t = team(striker);
        let own = if t == 0 { 1.0 } else { -1.0 };
        let far = pos.0.distance(ball) + if (pos.0.z - ball.z) * own < 0.0 { 25.0 } else { 0.0 };
        if first[t].is_none_or(|f| far < f.0) {
            first[t] = Some((far, entity));
        }
    }
    let (pace, boosts) = match race.skill {
        Skill::Easy => (0.62, false),
        Skill::Medium => (0.82, true),
        Skill::Hard => (1.0, true),
    };
    for (entity, spec, state, pos, rot, mut velocity, mut input, striker) in &mut cars {
        let me = striker.as_ref().map_or(0, |s| s.team);
        if striker.is_none() && !bot.as_ref().is_some_and(|b| b.0) {
            continue;
        }
        let own = if me == 0 { 1.0 } else { -1.0 };
        let goal = Vec3::new(0.0, 0.0, -own * HALF.y);
        let distance = pos.0.with_y(0.0).distance(ball.with_y(0.0));
        let soon = 0.7 * (distance / state.speed.abs().max(15.0)).min(1.4);
        let limit = Vec3::new(HALF.x - 5.0, 0.0, HALF.y - 3.0);
        let there = (ball + going * soon).with_y(0.0).clamp(-limit, limit);
        let shot = (goal - there).normalize_or(Vec3::Z);
        let to = there - pos.0.with_y(0.0);
        let square = to.normalize_or_zero().dot(shot);
        let attacks = first[me].is_some_and(|f| f.1 == entity);
        let mut most = f32::MAX;
        let target = if !attacks {
            // Hang back, between the ball and the own goal.
            let post = Vec3::new(0.0, 0.0, own * (HALF.y - 10.0));
            let place = post.lerp(there, 0.32);
            most = (0.9 * pos.0.distance(place) - 3.0).max(0.0);
            place
        } else if square > 0.5 || (to.length() < 5.0 && square > 0.2) {
            // Behind it: through it, toward the goal.
            there - shot * (0.35 * to.length()).min(6.0)
        } else {
            // Round it first, on the side where the car is.
            let across = shot.cross(Vec3::Y);
            let side = if to.dot(across) > 0.0 { -1.0 } else { 1.0 };
            (there - shot * 13.0 + across * side * 8.0).clamp(-limit, limit)
        };
        let local = rot.0.inverse() * (target - pos.0);
        let turn = local.x.atan2(-local.z).abs();
        let wish: f32 = if turn > 1.0 { 13.0 } else if turn > 0.5 { 22.0 } else { 70.0 };
        let error = wish.min(most) - state.speed;
        let reset = input.reset;
        *input = CarInput {
            throttle: (0.4 * error).clamp(0.0, pace),
            brake: (-0.12 * error - 0.2).clamp(0.0, 1.0),
            steer: steer_to(spec, state.speed.max(0.0), pos.0, rot.0, target),
            boost: (boosts && attacks && turn < 0.25 && to.length() > 10.0 && state.boost > 0.05) as i32 as f32,
            // Up for a ball in the air.
            jump: attacks && square > 0.4 && distance < 7.5 && (3.4..6.5).contains(&ball.y) && state.speed > 8.0,
            reset,
            ..default()
        };
        let Some(mut striker) = striker else { continue };
        // Upside down, or against a wall: back on its wheels, facing the
        // middle.
        let over = (rot.0 * Vec3::Y).y < 0.3 && state.speed.abs() < 6.0;
        let idle = state.speed.abs() < 1.5 && attacks;
        striker.stuck = if play.phase == Phase::Play && (over || idle) { striker.stuck + dt } else { 0.0 };
        if striker.stuck > 1.6 {
            striker.stuck = 0.0;
            if over {
                input.reset = true;
            } else {
                velocity.0 -= rot.0 * Vec3::NEG_Z * 9.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::PHYSICS_HZ;

    fn hall() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, crate::SimPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / PHYSICS_HZ)))
            .insert_resource(Level::Stadium)
            .insert_resource(Bot(true));
        crate::track::spawn_ground(&mut app.world_mut().commands(), true);
        spawn(&mut app.world_mut().commands(), &CarSpec::default());
        app.world_mut().spawn((car_bundle(CarSpec::default(), START), LapTimer::default(), Player));
        app.finish();
        app.cleanup();
        app
    }

    /// Four bots play: goals fall, on whichever side, and nothing gets out.
    #[test]
    fn a_match_is_played() {
        let mut app = hall();
        let mut over = false;
        for _ in 0..(240.0 * PHYSICS_HZ) as usize {
            app.update();
            for (pos, state) in app.world_mut().query::<(&Position, &CarState)>().iter(app.world()) {
                assert!(pos.0.x.abs() < HALF.x + 1.0 && pos.0.z.abs() < HALF.y + GOAL.z + 1.0 && (-0.5..HIGH + 1.0).contains(&pos.0.y), "a car at {} at {:.0} m/s", pos.0, state.speed);
            }
            over |= matches!(app.world().resource::<Match>().phase, Phase::Over(_));
            if over {
                break;
            }
        }
        let score = app.world().resource::<Match>().score;
        println!("the bots played {} : {}", score[0], score[1]);
        assert!(score[0] + score[1] > 0, "nobody scored in {MATCH} s");
    }
}
