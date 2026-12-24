//! What the player chose, kept in `saves/settings.ron`: the graphics'
//! quality, full screen, sound, the car's paint, the rivals.

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::{CameraUpdateSystems, Hdr},
    core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass},
    light::{cascade::Cascade, CascadeShadowConfig, Cascades, DirectionalLightShadowMap, ShadowFilteringMethod, SimulationLightSystems},
    post_process::{bloom::Bloom, motion_blur::MotionBlur},
    prelude::*,
    render::camera::{MipBias, TemporalJitter},
    window::{MonitorSelection, WindowMode},
};
use serde::{Deserialize, Serialize};

use crate::{controls::Player, game::{Game, Mode}, handling::Style, navi::{Navi, cities}, race::{Race, Skill}, route, shaders::Patched, sky::Mood, sound::Loudness, tempomat::Tempomat, tracks::TRACKS};

const FILE: &str = "saves/settings.ron";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];
}

#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub struct Graphics {
    pub quality: Quality,
    pub fullscreen: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    quality: Quality,
    fullscreen: bool,
    muted: bool,
    /// Which level of sound, when it is on.
    loud: usize,
    paint: usize,
    skill: usize,
    laps: u32,
    cup: bool,
    /// The best place in a cup, against each strength.
    cups: [usize; 3],
    mood: Mood,
    /// The circuit, by its key.
    track: String,
    /// Where on the autobahn one stopped, km.
    left_at: f64,
    /// On which way that was, and which is chosen, by their keys.
    left_on: String,
    road: String,
    /// Where the navigation is to lead; nowhere, if it is empty.
    to: String,
    /// What time it was there, and when the next drive begins, h.
    left_hour: f32,
    hour: f32,
    style: Style,
    /// What was driven last.
    drive: Mode,
    /// The tempomat: whether it is on, and at how many km/h.
    tempomat: (bool, u32),
}

impl Default for Saved {
    fn default() -> Self {
        Self { quality: Quality::default(), fullscreen: false, muted: false, loud: Loudness::default().level, paint: 0, skill: 1, laps: 3, cup: false, cups: [0; 3], mood: Mood::default(), track: TRACKS[0].key.into(), left_at: 0.0, left_on: route::ways()[0].key.clone(), road: route::ways()[0].key.clone(), to: String::new(), left_hour: 10.0, hour: 10.0, style: Style::default(), drive: Mode::Race, tempomat: (false, 130) }
    }
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            steady_shadows
                .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                .after(CameraUpdateSystems)
                .before(SimulationLightSystems::UpdateLightFrusta),
        );
        app.init_resource::<Graphics>().add_systems(PreStartup, load).add_systems(Update, (keys, apply, keep).chain());
    }
}

fn load(mut graphics: ResMut<Graphics>, mut loud: ResMut<Loudness>, mut game: ResMut<Game>, mut race: ResMut<Race>, mut mood: ResMut<Mood>, mut tempomat: ResMut<Tempomat>, mut navi: ResMut<Navi>) {
    let saved: Saved = std::fs::read_to_string(FILE).ok().and_then(|t| ron::from_str(&t).ok()).unwrap_or_default();
    // `RACING_QUALITY=low` for this run.
    graphics.quality = match std::env::var("RACING_QUALITY").as_deref() {
        Ok("low") => Quality::Low,
        Ok("medium") => Quality::Medium,
        Ok("high") => Quality::High,
        _ => saved.quality,
    };
    graphics.fullscreen = saved.fullscreen && !scripted();
    *loud = Loudness { off: saved.muted, level: saved.loud };
    game.paint = saved.paint;
    game.last = saved.drive;
    let track = std::env::var("RACING_LEVEL").ok().unwrap_or(saved.track);
    game.track = TRACKS.iter().position(|t| t.key == track).unwrap_or(0);
    // An hour is long: the menu offers to go on.
    game.left_at = saved.left_at;
    game.road = route::named(&saved.road);
    let on = game.left_at > 0.0 && saved.left_on == route::ways()[game.road].key;
    (game.left_on, game.left_hour) = (saved.left_on, saved.left_hour.rem_euclid(24.0));
    game.hour = if on { game.left_hour } else { saved.hour.rem_euclid(24.0) };
    // `RACING_HANDLING=loose` for this run.
    game.style = std::env::var("RACING_HANDLING").ok().and_then(|k| Style::named(&k)).unwrap_or(saved.style);
    game.from = if on { route::ways()[game.road].stops().len() } else { 0 };
    (tempomat.on, tempomat.kmh) = (saved.tempomat.0, saved.tempomat.1.clamp(Tempomat::SLOWEST, Tempomat::FASTEST));
    // `RACING_TO=KÖLN` for this run.
    navi.go(Some(std::env::var("RACING_TO").unwrap_or(saved.to)).filter(|to| cities().contains_key(to.as_str())));
    race.skill = Skill::ALL[saved.skill.min(2)];
    race.cups = saved.cups;
    race.laps = saved.laps.clamp(1, 9);
    if let Some(laps) = std::env::var("RACING_LAPS").ok().and_then(|l| l.parse().ok()) {
        race.laps = laps;
    }
    // `RACING_CUP=1` for this run.
    race.cup = std::env::var("RACING_CUP").map_or(saved.cup, |c| c == "1");
    *mood = match std::env::var("RACING_MOOD").as_deref() {
        Ok("afternoon") => Mood::Afternoon,
        Ok("sunset") => Mood::Sunset,
        Ok("rain") => Mood::Rain,
        Ok("night") => Mood::Night,
        _ => saved.mood,
    };
}

/// Screenshots and tours leave the player's settings alone.
fn scripted() -> bool {
    ["RACING_TOUR", "RACING_SCREENSHOT", "RACING_QUALITY", "RACING_MOOD", "RACING_LAPS", "RACING_CUP", "RACING_LEVEL", "RACING_HANDLING", "RACING_WAY", "RACING_TO", "RACING_DAMAGE", "RACING_KEYS", "RACING_HOUR", "RACING_WEATHER"].into_iter().any(|v| std::env::var_os(v).is_some())
}

fn keep(graphics: Res<Graphics>, loud: Res<Loudness>, game: Res<Game>, race: Res<Race>, mood: Res<Mood>, tempomat: Res<Tempomat>, navi: Res<Navi>, mut last: Local<Option<Saved>>) {
    let now = Saved {
        quality: graphics.quality,
        fullscreen: graphics.fullscreen,
        muted: loud.off,
        loud: loud.level,
        paint: game.paint,
        skill: Skill::ALL.iter().position(|s| *s == race.skill).unwrap_or(1),
        laps: race.laps,
        cup: race.cup,
        cups: race.cups,
        mood: *mood,
        // In a cup it is on its way round all of them.
        track: TRACKS[if game.mode == Mode::Race && race.cup { race.standing.home } else { game.track }].key.into(),
        left_at: game.left_at,
        left_on: game.left_on.clone(),
        road: route::ways()[game.road].key.clone(),
        to: navi.goal.clone().unwrap_or_default(),
        left_hour: game.left_hour,
        hour: game.hour,
        style: game.style,
        drive: game.last,
        tempomat: (tempomat.on, tempomat.kmh),
    };
    if last.is_none() {
        *last = Some(now);
        return;
    }
    if last.as_ref() == Some(&now) || scripted() {
        return;
    }
    let text = ron::ser::to_string_pretty(&now, ron::ser::PrettyConfig::default()).unwrap_or_default();
    if let Err(e) = std::fs::create_dir_all("saves").and_then(|_| std::fs::write(FILE, text)) {
        warn!("could not save the settings: {e}");
    }
    *last = Some(now);
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut graphics: ResMut<Graphics>) {
    if keys.just_pressed(KeyCode::F11) {
        graphics.fullscreen = !graphics.fullscreen;
    }
}

fn apply(
    mut commands: Commands,
    graphics: Res<Graphics>,
    cameras: Query<Entity, With<Camera3d>>,
    suns: Query<Entity, With<DirectionalLight>>,
    mut window: Single<&mut Window>,
    patched: Res<Patched>,
    mut done: Local<Option<Graphics>>,
) {
    let patched = patched.0;
    if patched.is_none() {
        return;
    }
    if done.as_ref() == Some(&*graphics) || cameras.is_empty() || suns.is_empty() {
        return;
    }
    let mode = if graphics.fullscreen { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
    if window.mode != mode {
        window.mode = mode;
    }
    if done.as_ref().is_some_and(|d| d.quality == graphics.quality) {
        *done = Some(graphics.clone());
        return;
    }
    *done = Some(graphics.clone());
    let quality = graphics.quality;
    for camera in &cameras {
        let mut camera = commands.entity(camera);
        camera.insert((Hdr, if quality == Quality::Low { Msaa::Off } else { Msaa::Sample4 }));
        // `Gaussian` is a lighter filter of our own, see `shaders`; Bevy's
        // hangs Intel's graphics.
        let soft = quality != Quality::Low && patched == Some(true);
        camera.insert(if soft { ShadowFilteringMethod::Gaussian } else { ShadowFilteringMethod::Hardware2x2 });
        if quality == Quality::Low {
            // Seen once a pixel, thin things come and go from one picture to
            // the next: fences, posts, signs, treetops. So each looks a little
            // beside the last, and what one sees is many of them together.
            // Four looks a pixel calmed little, and take a weak graphics card
            // far longer. The depth pass is for more than that: without it,
            // everything hidden behind something else is lit for nothing.
            camera.remove::<(MotionBlur, Bloom)>().insert((TemporalAntiAliasing::default(), MipBias(0.0), DepthPrepass, MotionVectorPrepass));
        } else {
            camera.remove::<(TemporalAntiAliasing, TemporalJitter, MipBias)>();
            camera.insert((MotionBlur { shutter_angle: 0.5, samples: if quality == Quality::High { 8 } else { 6 } }, Bloom { intensity: 0.05, ..Bloom::NATURAL }));
        }
    }
    // The car's own map, and how far each of the others reaches, m.
    let (size, reach): (_, &[f32]) = match quality {
        Quality::Low => (1024, &[6.0, 90.0]),
        Quality::Medium => (2048, &[6.0, 42.0, 230.0]),
        Quality::High => (2048, &[6.0, 28.0, 95.0, 330.0]),
    };
    commands.insert_resource(DirectionalLightShadowMap { size });
    for sun in &suns {
        commands.entity(sun).insert(CascadeShadowConfig { bounds: reach.to_vec(), overlap_proportion: 0.2, minimum_distance: 0.1 });
    }
}

/// How wide the first shadow map is: it goes with the player's car, which
/// just fits in, however it turns.
const CAR_MAP: f32 = 5.6;

/// Where the shadow maps lie. Bevy sizes them by the view, which here widens
/// and narrows all the time with speed, boost and braking: every shadow's
/// edge was drawn on another grid each time, and crawled.
///
/// The first one belongs to the player's car and moves along with it, so the
/// car and its shadow are drawn alike from frame to frame. The others lie
/// before the camera, each on a grid that never changes, so what stands
/// still is drawn alike. Which one counts for a place is up to `sun_shadow`
/// in `changes.wesl`.
fn steady_shadows(
    map: Res<DirectionalLightShadowMap>,
    patched: Res<Patched>,
    cars: Query<&GlobalTransform, With<Player>>,
    views: Query<&GlobalTransform>,
    mut suns: Query<(&GlobalTransform, &CascadeShadowConfig, &mut Cascades)>,
) {
    if patched.0 != Some(true) {
        return;
    }
    let car = cars.iter().next();
    for (sun, config, mut cascades) in &mut suns {
        for (view, slices) in &mut cascades.cascades {
            let Ok(camera) = views.get(*view) else { continue };
            let ahead = camera.forward().with_y(0.0).normalize_or_zero();
            for (i, (slice, &far)) in slices.iter_mut().zip(&config.bounds).enumerate() {
                *slice = match car {
                    Some(car) if i == 0 => cascade(car.translation(), CAR_MAP, map.size as f32, sun.rotation(), false),
                    _ => {
                        let side = far / 0.92;
                        cascade(camera.translation() + ahead * side * 0.42, side, map.size as f32, sun.rotation(), true)
                    }
                };
            }
        }
    }
}

/// A map `side` metres square across the sun's light round `middle`; on whole
/// texels of a grid that stays put, if `fixed`.
fn cascade(middle: Vec3, side: f32, texels: f32, sun: Quat, fixed: bool) -> Cascade {
    let texel = side / texels;
    let deep = 1.5 * side + 110.0;
    let snap = |v: f32| if fixed { (v / texel).floor() * texel } else { v };
    let at = sun.inverse() * middle;
    let corner = Vec3::new(snap(at.x), snap(at.y), at.z + deep / 2.0);
    let cascade_from_world = Mat4::from_translation(-corner) * Mat4::from_quat(sun.inverse());
    let clip_from_cascade = Mat4::from_cols(
        Vec4::new(2.0 / side, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / side, 0.0, 0.0),
        Vec4::new(0.0, 0.0, deep.recip(), 0.0),
        Vec4::new(0.0, 0.0, 1.0, 1.0),
    );
    Cascade {
        world_from_cascade: Mat4::from_quat(sun) * Mat4::from_translation(corner),
        clip_from_cascade,
        clip_from_world: clip_from_cascade * cascade_from_world,
        texel_size: texel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_grids_stay_put_while_the_camera_moves() {
        let sun = Transform::default().looking_to(Vec3::new(0.6, -0.5, -0.6), Vec3::Y).rotation;
        // Where a point falls on a map, in texels.
        let place = |c: &Cascade, p: Vec3| c.clip_from_world.project_point3(p).xy() * 1024.0;
        let cell = |c: &Cascade| place(c, Vec3::new(403.0, 0.0, -108.0)).rem_euclid(Vec2::ONE);
        let car = |k: f32| Vec3::new(400.0 + 0.013 * k, 0.6, -100.0 - 0.21 * k);
        let (first, own) = (cascade(car(0.0), 40.0, 2048.0, sun, true), cascade(car(0.0), CAR_MAP, 2048.0, sun, false));
        for k in 1..40 {
            let k = k as f32;
            let off = (cell(&cascade(car(k), 40.0, 2048.0, sun, true)) - cell(&first)).abs();
            let off = off.min(1.0 - off);
            assert!(off.max_element() < 0.02, "moved {off} of a texel at {k}");
            // And the car's own goes along with it.
            let wing = Vec3::new(0.9, 0.2, 1.7);
            let off = (place(&cascade(car(k), CAR_MAP, 2048.0, sun, false), car(k) + wing) - place(&own, car(0.0) + wing)).abs();
            assert!(off.max_element() < 0.1, "the car moved {off} of a texel at {k}");
        }
    }

    #[test]
    fn the_car_fits_its_shadow_map() {
        let sun = Transform::default().looking_to(Vec3::new(0.3, -0.2, 0.9), Vec3::Y).rotation;
        let map = cascade(Vec3::ZERO, CAR_MAP, 2048.0, sun, false);
        for turn in 0..32 {
            let turn = Quat::from_rotation_y(turn as f32 * 0.2);
            for corner in [Vec3::new(0.98, -0.6, 2.3), Vec3::new(0.8, 0.62, 0.4), Vec3::new(-0.8, -0.6, -2.35)] {
                let at = map.clip_from_world.project_point3(turn * corner);
                assert!(at.xy().abs().max_element() < 0.93 && at.z > 0.0 && at.z < 1.0, "{corner} is at {at}");
            }
        }
    }

    /// A file from before there was more than one way still says where one was.
    #[test]
    fn old_settings_still_count() {
        let saved: Saved = ron::from_str("(paint: 3, left_at: 191.0, mood: Rain)").unwrap();
        assert!(saved.left_at == 191.0 && saved.paint == 3 && saved.hour == 10.0);
        assert_eq!(route::ways()[route::named(&saved.left_on)].ends(), ("FLENSBURG", "KONSTANZ"));
    }
}
