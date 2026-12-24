//! Where the player sees from: the chase camera; and debug gizmos.

use avian3d::prelude::LinearVelocity;
use std::f32::consts::{PI, TAU};

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    post_process::motion_blur::MotionBlur,
    prelude::*,
    transform::TransformSystems,
};

use crate::{
    car::{CarSpec, CarState},
    circuit::{Circuit, WIDTH},
    controls::Player,
    game::{Game, Mode},
    photo::Photo,
    picker::Picker,
    race::{COUNTDOWN, Phase, Race},
    stadium::Ball,
};

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ViewSettings>()
            .init_resource::<Shake>()
            .add_systems(Startup, setup)
            .add_systems(Update, (toggles.run_if(not(crate::picker::picking)), gizmos))
            .add_systems(PostUpdate, chase.before(TransformSystems::Propagate));
    }
}

#[derive(Resource)]
pub struct ViewSettings {
    pub gizmos: bool,
    pub camera: CameraMode,
    pub fov_slow: f32,
    pub fov_fast: f32,
    pub distance: f32,
    pub height: f32,
    /// How fast the camera swings round behind the car, 1/s.
    pub swing: f32,
    /// How much the camera looks along the direction of travel instead of the heading.
    pub drift_look: f32,
    /// How stiffly the camera follows the car up and down, 1/s. It keeps
    /// pace with steady climbs and falls; a landing's sudden stop carries
    /// it on a little further down before it catches up (higher: less).
    pub vertical_follow: f32,
    /// How much knocks and speed shake the camera (0 = not at all).
    pub shake: f32,
    /// How much braking and cornering move the camera (0 = not at all).
    pub push: f32,
    /// Where there is a ball, look at it.
    pub ball: bool,
    /// Motion blur: the share of a frame the shutter is open (0 = off).
    pub motion_blur: f32,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            gizmos: std::env::var_os("RACING_GIZMOS").is_some(),
            camera: CameraMode::Chase,
            fov_slow: 62.0,
            fov_fast: 82.0,
            distance: 6.2,
            height: 2.0,
            swing: 5.0,
            drift_look: 0.4,
            vertical_follow: 12.0,
            shake: 1.0,
            push: 1.0,
            ball: true,
            motion_blur: 0.5,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CameraMode {
    Chase,
    Far,
    Hood,
}

#[derive(Component, Default)]
pub struct Chase {
    yaw: f32,
    speed: f32,
    /// The height it follows, and how fast that moves.
    y: f32,
    vy: f32,
    /// The car's acceleration as the camera feels it, g: forward, right.
    push: Vec2,
    ready: bool,
    /// So many frames without motion blur: it is somewhere else than before.
    blink: u8,
    /// Where it was a frame ago.
    before: Option<Transform>,
    /// Moved by hand from where it would be, rad: round the car, and up.
    look: Vec2,
    /// For so long nobody has moved it, s.
    alone: f32,
    /// Farther away than usual by the mouse's wheel: so many times two.
    far: f32,
    /// Which camera beside the road it is, after a race.
    spot: Option<usize>,
}

/// Metres from one camera beside the road to the next, about.
const SPOTS: f32 = 130.0;

/// After a race one sees it as on television: cameras hang over the edge of the
/// road, and each has the car from a good way before it until it is past.
/// Which one, for a car so many metres past the line, and where it is.
fn beside(circuit: &Circuit, metres: f32) -> (usize, Vec3) {
    let count = (circuit.length / SPOTS).round();
    let apart = circuit.length / count;
    let k = ((metres + 0.38 * apart).rem_euclid(circuit.length) / apart).min(count - 1.0) as usize;
    let side = if k.is_multiple_of(2) { -1.0 } else { 1.0 };
    (k, circuit.at_line((k as f32 + 0.31) * apart).across(side * (WIDTH / 2.0 - 0.6), 4.0))
}

/// How fast the right stick moves the camera, rad/s: round, and up.
const ROUND: Vec2 = Vec2::new(3.0, 1.6);
/// How far the mouse moves it with a button down, rad for each pixel.
const DRAGGED: f32 = 0.005;
/// Left alone for so long it goes back behind a car that drives, s.
const PATIENCE: f32 = 1.4;

impl Chase {
    /// The right stick moves it round the car and up and down, or the mouse
    /// that is `dragged`, and there it stays while the car stands; behind one
    /// that drives it comes back.
    fn look_round(&mut self, stick: Vec2, dragged: Option<Vec2>, speed: f32, inside: bool, real: f32, dt: f32) {
        let far = stick.length();
        if far > 0.15 {
            let turn = stick / far * ((far - 0.15) / 0.85).min(1.0).powf(1.6);
            // To the right looks to the right, and up looks up: from below.
            self.look -= turn * ROUND * real.min(0.05);
            self.alone = 0.0;
        } else if let Some(by) = dragged {
            self.look -= Vec2::new(by.x, -by.y) * DRAGGED;
            self.alone = 0.0;
        } else {
            self.alone += dt;
        }
        // The short way back.
        self.look.x = (self.look.x + PI).rem_euclid(TAU) - PI;
        if inside {
            self.look = self.look.clamp(Vec2::new(-2.0, -0.6), Vec2::new(2.0, 0.6));
        }
        self.look.y = self.look.y.clamp(-0.6, 1.25);
        if self.alone > PATIENCE && speed.abs() > 3.0 {
            self.look *= (-3.5 * dt).exp();
        }
    }

    /// Whether it is somewhere else than a frame ago, and not only further on
    /// with the car, which has `moved` by so much.
    fn jumped(&mut self, now: Transform, moved: Vec3) -> bool {
        let before = self.before.replace(now);
        before.is_none_or(|b| now.translation.distance(b.translation + moved) > 2.0 || now.rotation.angle_between(b.rotation) > 0.3)
    }

    /// The world has turned under it and risen (see `autobahn`).
    pub fn turn(&mut self, by: f32, up: f32) {
        self.yaw += by;
        self.y += up;
        self.blink = 2;
    }
}

/// Camera shake: 0 to 1, squared into an offset. Knocks add to it, it
/// fades by itself.
#[derive(Resource, Default)]
pub struct Shake {
    pub trauma: f32,
    /// Speed's own small buzz, 0 to 1.
    pub buzz: f32,
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: 62f32.to_radians(), near: 0.1, far: 5000.0, ..default() }),
        Tonemapping::TonyMcMapface,
        Transform::from_xyz(0.0, 3.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
        Chase::default(),
    ));
}

fn toggles(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, game: Res<Game>, mut settings: ResMut<ViewSettings>) {
    if keys.just_pressed(KeyCode::KeyG) {
        settings.gizmos = !settings.gizmos;
    }
    // In a menu the same buttons are for that.
    if game.mode == Mode::Menu || game.paused || game.results {
        return;
    }
    let pad = |b: GamepadButton| pads.iter().any(|p| p.just_pressed(b));
    if keys.just_pressed(KeyCode::KeyV) || (game.mode == Mode::Stadium && pad(GamepadButton::DPadUp)) {
        settings.ball = !settings.ball;
    }
    if keys.just_pressed(KeyCode::KeyC) || pad(GamepadButton::Select) {
        settings.camera = match settings.camera {
            CameraMode::Chase => CameraMode::Far,
            CameraMode::Far => CameraMode::Hood,
            CameraMode::Hood => CameraMode::Chase,
        };
    }
}

/// `RACING_EYE=x,y,z,x,y,z`: a camera that stands there and looks there; with
/// `x,y,z` only it goes along with the car, there from it, and looks at it.
pub struct Fixed(Option<(Vec3, Option<Vec3>)>);

impl Default for Fixed {
    fn default() -> Self {
        let numbers: Vec<f32> = std::env::var("RACING_EYE").unwrap_or_default().split(',').filter_map(|n| n.trim().parse().ok()).collect();
        Self(matches!(numbers.len(), 3 | 6).then(|| (Vec3::from_slice(&numbers), numbers.get(3..6).map(Vec3::from_slice))))
    }
}

pub fn chase(
    time: Res<Time>,
    settings: Res<ViewSettings>,
    car: Single<(&Transform, &CarState, &LinearVelocity), With<Player>>,
    camera: Single<(&mut Transform, &mut Projection, &mut Chase, Option<&mut MotionBlur>, Option<&mut TemporalAntiAliasing>), (Without<Player>, Without<Ball>)>,
    shake: Res<Shake>,
    real: Res<Time<Real>>,
    game: Res<Game>,
    race: Res<Race>,
    mut kick: Local<f32>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    balls: Query<&Transform, (With<Ball>, Without<Player>, Without<Chase>)>,
    (picker, photo, fixed, circuit): (Res<Picker>, Res<Photo>, Local<Fixed>, Option<Res<Circuit>>),
    (buttons, mouse, wheel): (Res<ButtonInput<MouseButton>>, Res<AccumulatedMouseMotion>, Res<AccumulatedMouseScroll>),
) {
    let dt = time.delta_secs();
    let (car_tf, state, velocity) = *car;
    let (mut cam_tf, mut projection, mut chase, blur, smooth) = camera.into_inner();
    let back = keys.pressed(KeyCode::KeyQ) || pads.iter().any(|p| p.pressed(GamepadButton::RightThumb));
    let seen = circuit.filter(|_| game.mode == Mode::Race && game.results).map(|c| beside(&c, c.from_line(c.nearest(car_tf.translation, None).0)));
    if chase.spot != seen.map(|s| s.0) {
        // From one camera to the next.
        chase.spot = seen.map(|s| s.0);
        chase.blink = 2;
    }
    let blink = chase.blink > 0;
    chase.blink = chase.blink.saturating_sub(1);
    if let Some(mut blur) = blur {
        // Looking back, the road rushing by would drag the car's colour along.
        let shutter = if back || blink || chase.look.length() > 0.5 { 0.0 } else { settings.motion_blur };
        blur.shutter_angle = shutter;
    }

    if !picker.busy {
        let mut stick = pads.iter().map(|p| p.right_stick()).fold(Vec2::ZERO, |a, b| if b.length() > a.length() { b } else { a });
        if photo.on {
            // Nothing else to do for the rest of the hand.
            let held = |more: &[KeyCode], less: &[KeyCode], pad: [GamepadButton; 2]| {
                let on = |keyed: &[KeyCode], b| (keys.any_pressed(keyed.iter().copied()) || pads.iter().any(|p| p.pressed(b))) as i32 as f32;
                on(more, pad[0]) - on(less, pad[1])
            };
            use {GamepadButton as Pad, KeyCode as Key};
            stick += 0.7 * Vec2::new(held(&[Key::ArrowRight, Key::KeyD], &[Key::ArrowLeft, Key::KeyA], [Pad::DPadRight, Pad::DPadLeft]), held(&[Key::ArrowUp, Key::KeyW], &[Key::ArrowDown, Key::KeyS], [Pad::DPadUp, Pad::DPadDown]));
            chase.far -= 1.2 * real.delta_secs().min(0.05) * held(&[Key::PageUp], &[Key::PageDown], [Pad::RightTrigger, Pad::LeftTrigger]);
        }
        // In a menu the mouse is for that.
        let free = game.mode != Mode::Menu && !game.paused && !game.results || photo.on;
        let dragged = (free && buttons.any_pressed([MouseButton::Left, MouseButton::Right, MouseButton::Middle])).then_some(mouse.delta);
        if free {
            let lines = wheel.delta.y * if wheel.unit == MouseScrollUnit::Pixel { 1.0 / 40.0 } else { 1.0 };
            chase.far = (chase.far - 0.15 * lines).clamp(-0.8, 1.2);
        }
        chase.look_round(stick, dragged, state.speed, settings.camera == CameraMode::Hood && game.mode != Mode::Menu, real.delta_secs(), dt);
    }
    let forward = car_tf.rotation * Vec3::NEG_Z;
    let heading = (-forward.x).atan2(-forward.z);
    // Look partly along the direction of travel, so a drift shows the car
    // sideways in the frame instead of swinging the world round.
    let mut target = heading - state.body_slip * settings.drift_look;
    let ball = balls.iter().next().map(|b| b.translation).filter(|b| settings.ball && b.y > -5.0);
    let mut swing = settings.swing;
    if let Some(ball) = ball {
        let to = ball - car_tf.translation;
        swing = 9.0;
        // Right over the car it is nowhere: stay as it was.
        target = if to.with_y(0.0).length() > 4.0 { (-to.x).atan2(-to.z) } else { chase.yaw };
    }
    if !chase.ready {
        chase.yaw = heading;
        chase.y = car_tf.translation.y;
        chase.ready = true;
        // However one turned it in the menu, a drive begins behind the car.
        if game.mode != Mode::Menu {
            chase.look = Vec2::ZERO;
        }
    }
    let mut delta = (target - chase.yaw) % std::f32::consts::TAU;
    if delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    } else if delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    chase.yaw += delta * (1.0 - (-swing * dt).exp());
    // Distance grows with speed, a little behind it, so acceleration pulls away from the camera.
    chase.speed += (state.speed.abs() - chase.speed) * (1.0 - (-2.0 * dt).exp());

    // Braking brings the car toward the camera and tightens the view; a
    // turn tilts it.
    let felt = state.accel.clamp(Vec2::new(-3.0, -3.0), Vec2::new(1.0, 3.0));
    chase.push = chase.push.lerp(felt, 1.0 - (-7.0 * dt).exp());
    let push = chase.push * settings.push;

    let yaw = chase.yaw + chase.look.x;
    let dir = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    let fast = (chase.speed / 75.0).clamp(0.0, 1.0);
    // Boost widens the view for as long as it burns.
    *kick += (state.boosting as i32 as f32 - *kick) * (1.0 - (-5.0 * dt).exp());
    let mut fov = settings.fov_slow + (settings.fov_fast - settings.fov_slow) * fast * fast.sqrt() + 9.0 * *kick + 1.8 * push.x.min(0.0);
    let car_pos = car_tf.translation;

    // Height: a critically damped spring toward the car's, fed its vertical
    // speed, so it lags only when that speed changes suddenly. Stepped
    // finely enough to stay stable on a slow frame.
    let w = settings.vertical_follow.max(1.0);
    let steps = (dt * 240.0).ceil().max(1.0);
    let h = dt / steps;
    for _ in 0..steps as usize {
        let pull = w * w * (car_pos.y - chase.y) + 2.0 * w * (velocity.y - chase.vy);
        chase.vy += pull * h;
        chase.y += chase.vy * h;
    }
    // A reset teleports the car: don't trail far behind it.
    chase.y = chase.y.clamp(car_pos.y - 1.0, car_pos.y + 1.0);

    match settings.camera {
        CameraMode::Chase | CameraMode::Far => {
            let far = if settings.camera == CameraMode::Far { 1.6 } else { 1.0 } * chase.far.exp2();
            let distance = (settings.distance + chase.speed * 0.012 + 0.3 * push.x) * far;
            let follow = Vec3::new(car_pos.x, chase.y, car_pos.z);
            // Round it on a ball, and not into the ground.
            let (up, out) = chase.look.y.sin_cos();
            let eye = follow - dir * distance * out + Vec3::Y * (settings.height * far + distance * up).max(0.1);
            cam_tf.translation = eye;
            // A ball up in the air lifts the view.
            let lift = ball.map_or(0.0, |b| ((b.y - car_pos.y - 2.0) * 0.16).clamp(0.0, 1.8));
            // Past the car, unless one looks at it from the side or from above.
            let past = 2.5 * (1.0 - chase.look.length()).max(0.0);
            cam_tf.look_at(follow + Vec3::Y * (0.8 + lift) + dir * past, Vec3::Y);
            cam_tf.rotate_local_z(-(0.9 * push.y).to_radians());
        }
        CameraMode::Hood => {
            cam_tf.translation = car_tf.transform_point(Vec3::new(0.0, 0.75, -0.6));
            cam_tf.rotation = car_tf.rotation * Quat::from_rotation_y(chase.look.x) * Quat::from_rotation_x(-chase.look.y);
        }
    }
    // Held: a look over the shoulder.
    if back {
        let ahead = Quat::from_rotation_y(chase.yaw) * Vec3::NEG_Z;
        cam_tf.translation = car_pos + ahead * 6.0 + Vec3::Y * 1.7;
        cam_tf.look_at(car_pos + Vec3::Y * 0.7 - ahead * 4.0, Vec3::Y);
    }
    if game.mode == Mode::Menu {
        // Slowly round the parked car, which stands right of the menu.
        let a = real.elapsed_secs() * 0.10 + 0.6 + chase.look.x;
        let out = Vec3::new(a.sin(), 0.0, a.cos());
        cam_tf.translation = car_pos + out * 6.8 + Vec3::Y * (0.75 + 0.35 * (a * 0.7).sin() + 5.0 * chase.look.y).max(-0.2);
        cam_tf.look_at(car_pos + Vec3::Y * 0.15 + out.cross(Vec3::Y) * 2.4, Vec3::Y);
        fov = 42.0;
        chase.ready = false;
    } else if let Phase::Countdown(left) = race.phase
        && left > 1.0
    {
        // From in front of the grid round to behind the car.
        let t = 1.0 - (left - 1.0) / (COUNTDOWN - 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let ahead = cam_tf.translation + cam_tf.rotation * Vec3::NEG_Z * 9.0;
        let behind = cam_tf.translation - car_pos;
        cam_tf.translation = car_pos + Quat::from_rotation_y(-(1.0 - t) * 2.7) * behind * Vec3::new(1.0, 0.45 + 0.55 * t, 1.0);
        let look = car_pos.lerp(ahead, ((t - 0.8) * 5.0).clamp(0.0, 1.0));
        cam_tf.look_at(look + Vec3::Y * 0.4 * (1.0 - t), Vec3::Y);
    }
    let mut moved = velocity.0 * dt;
    if let Some((_, eye)) = seen {
        let to = car_pos + Vec3::Y * 0.3 - eye;
        // As large wherever it is, within reason.
        fov = (2.0 * (4.6 / to.length()).atan()).to_degrees().clamp(11.0, 58.0);
        *cam_tf = Transform::from_translation(eye).looking_to(to, Vec3::Y);
        // Beside the results, not behind them.
        let wide = if let Projection::Perspective(p) = &*projection { p.aspect_ratio } else { 1.0 };
        cam_tf.rotate_local_y(-(0.55 * wide * (fov.to_radians() / 2.0).tan()).atan());
        moved = Vec3::ZERO;
    }
    if let Some((eye, look)) = fixed.0 {
        let (eye, look) = look.map_or_else(|| (car_tf.transform_point(eye), car_pos), |look| (eye, look));
        *cam_tf = Transform::from_translation(eye).looking_at(look, Vec3::Y);
        fov = 62.0;
    }
    // What the last pictures showed is not here: not a trace of it.
    let jumped = chase.jumped(*cam_tf, moved) || blink;
    if let Some(mut smooth) = smooth
        && jumped
    {
        smooth.reset = true;
    }
    // Shake: a few incommensurate sines, so it never repeats visibly.
    let amount = (shake.trauma * shake.trauma + 0.15 * shake.buzz) * settings.shake;
    if amount > 0.0 {
        let t = time.elapsed_secs();
        let wave = |f: f32, p: f32| (t * f + p).sin() * 0.6 + (t * f * 2.31 + p * 1.7).sin() * 0.4;
        let right = cam_tf.rotation * Vec3::X;
        cam_tf.translation += (right * wave(31.0, 0.0) + Vec3::Y * wave(27.0, 1.3)) * 0.12 * amount;
        cam_tf.rotate_local_z(wave(19.0, 2.1) * 0.03 * amount);
    }
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = fov.to_radians();
    }
}

fn gizmos(settings: Res<ViewSettings>, cars: Query<(&GlobalTransform, &CarSpec, &CarState)>, mut gizmos: Gizmos) {
    if !settings.gizmos {
        return;
    }
    for (tf, spec, state) in &cars {
        let com = tf.transform_point(spec.center_of_mass());
        gizmos.sphere(Isometry3d::from_translation(com), 0.12, Color::srgb(1.0, 1.0, 0.0));
        for (i, wheel) in state.wheels.iter().enumerate() {
            let strut = tf.transform_point(spec.mount(i) + Vec3::Y * (spec.bump_travel + 0.2));
            if !wheel.grounded {
                gizmos.line(strut, tf.transform_point(spec.mount(i) - Vec3::Y * (spec.droop_travel + spec.wheel_radius)), Color::srgb(1.0, 0.2, 0.2));
                continue;
            }
            let contact = tf.transform_point(wheel.contact);
            gizmos.line(strut, contact, Color::srgb(0.2, 1.0, 0.3));
            // Force per wheel, 1 m per 5 kN, green to red as it nears the limit.
            let force = tf.affine().transform_vector3(wheel.force) / 5000.0;
            let t = wheel.usage.clamp(0.0, 1.2) / 1.2;
            let color = Color::srgb(t * 2.0, 2.0 - 2.0 * t, 0.1);
            gizmos.arrow(contact, contact + force, color);
            let load = tf.affine().transform_vector3(Vec3::Y) * wheel.load / 10000.0;
            gizmos.line(contact, contact + load, Color::srgb(0.3, 0.5, 1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::TRACKS;

    #[test]
    fn the_camera_stays_where_it_is_put_until_one_drives() {
        let dt = 1.0 / 60.0;
        let mut chase = Chase::default();
        for _ in 0..30 {
            chase.look_round(Vec2::X, None, 0.0, false, dt, dt);
        }
        // To the right is clockwise from above.
        assert!((chase.look.x + 1.5).abs() < 0.1, "{}", chase.look);
        let there = chase.look;
        for _ in 0..600 {
            chase.look_round(Vec2::ZERO, None, 0.0, false, dt, dt);
        }
        assert_eq!(chase.look, there, "the car stands");
        for _ in 0..600 {
            chase.look_round(Vec2::ZERO, None, 30.0, false, dt, dt);
        }
        assert!(chase.look.length() < 0.01, "it drives: {}", chase.look);
        // A stick that does not quite come back to the middle moves nothing.
        chase.look_round(Vec2::splat(0.08), None, 0.0, false, dt, dt);
        assert!(chase.look.length() < 0.01);
        // The mouse to the right looks to the right, too.
        chase.look_round(Vec2::ZERO, Some(Vec2::new(100.0, 0.0)), 30.0, false, dt, dt);
        assert!((chase.look.x + 0.5).abs() < 0.05, "{}", chase.look);
        // Not under the road, nor over the top.
        for up in [1.0, -1.0] {
            for _ in 0..300 {
                chase.look_round(Vec2::new(0.0, up), None, 0.0, false, dt, dt);
            }
            assert!((-0.61..1.26).contains(&chase.look.y));
        }
    }

    /// Round every circuit, by one camera after the other: each sees the car
    /// from not too far, and hangs over the road, not in it.
    #[test]
    fn the_cameras_beside_the_road_have_the_car() {
        for track in &TRACKS {
            let circuit = Circuit::of(track);
            let mut last = 0;
            for metres in 0..circuit.length as usize {
                let car = circuit.at_line(metres as f32).across(0.0, 0.5);
                let (k, eye) = beside(&circuit, metres as f32);
                assert!((3.0..105.0).contains(&eye.distance(car)), "{}: {} m from it at {metres}", track.name, eye.distance(car));
                assert!(k == last || k == last + 1 || k == 0, "{}: from {last} to {k}", track.name);
                last = k;
            }
            assert!(last == 0 && circuit.length / SPOTS > 10.0);
        }
    }

    #[test]
    fn it_knows_when_it_is_somewhere_else() {
        let mut chase = Chase::default();
        let mut at = Transform::default();
        assert!(chase.jumped(at, Vec3::ZERO), "the first picture");
        // At 300 km/h, ten and sixty times a second.
        for dt in [0.1, 1.0 / 60.0] {
            let moved = Vec3::NEG_Z * 83.0 * dt;
            at.translation += moved + Vec3::Y * 0.05;
            at.rotate_y(0.1);
            assert!(!chase.jumped(at, moved), "only further on");
        }
        at.rotate_y(PI);
        assert!(chase.jumped(at, Vec3::ZERO), "looking back");
        at.translation.x += 40.0;
        assert!(chase.jumped(at, Vec3::ZERO), "back on the road");
        assert!(!chase.jumped(at, Vec3::ZERO));
    }
}
