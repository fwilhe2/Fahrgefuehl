//! What the player chose, kept in `saves/settings.ron`: the graphics'
//! quality, full screen, sound, the car's paint, the rivals.

use bevy::{
    anti_alias::fxaa::Fxaa,
    camera::{CameraUpdateSystems, Hdr},
    core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass},
    light::{cascade::Cascade, CascadeShadowConfig, CascadeShadowConfigBuilder, Cascades, DirectionalLightShadowMap, ShadowFilteringMethod, SimulationLightSystems},
    post_process::{bloom::Bloom, motion_blur::MotionBlur},
    prelude::*,
    window::{MonitorSelection, WindowMode},
};
use serde::{Deserialize, Serialize};

use crate::{game::Game, handling::Style, race::{Race, Skill}, route, shaders::Patched, sky::Mood, sound::Muted, tempomat::Tempomat, tracks::TRACKS};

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
    paint: usize,
    skill: usize,
    laps: u32,
    mood: Mood,
    /// The circuit, by its key.
    track: String,
    /// Where on the autobahn one stopped, km.
    left_at: f64,
    style: Style,
    /// The tempomat: whether it is on, and at how many km/h.
    tempomat: (bool, u32),
}

impl Default for Saved {
    fn default() -> Self {
        Self { quality: Quality::default(), fullscreen: false, muted: false, paint: 0, skill: 1, laps: 3, mood: Mood::default(), track: TRACKS[0].key.into(), left_at: 0.0, style: Style::default(), tempomat: (false, 130) }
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

fn load(mut graphics: ResMut<Graphics>, mut muted: ResMut<Muted>, mut game: ResMut<Game>, mut race: ResMut<Race>, mut mood: ResMut<Mood>, mut tempomat: ResMut<Tempomat>) {
    let saved: Saved = std::fs::read_to_string(FILE).ok().and_then(|t| ron::from_str(&t).ok()).unwrap_or_default();
    // `RACING_QUALITY=low` for this run.
    graphics.quality = match std::env::var("RACING_QUALITY").as_deref() {
        Ok("low") => Quality::Low,
        Ok("medium") => Quality::Medium,
        Ok("high") => Quality::High,
        _ => saved.quality,
    };
    graphics.fullscreen = saved.fullscreen && !scripted();
    muted.0 = saved.muted;
    game.paint = saved.paint;
    let track = std::env::var("RACING_LEVEL").ok().unwrap_or(saved.track);
    game.track = TRACKS.iter().position(|t| t.key == track).unwrap_or(0);
    // An hour is long: the menu offers to go on.
    game.left_at = saved.left_at;
    // `RACING_HANDLING=loose` for this run.
    game.style = std::env::var("RACING_HANDLING").ok().and_then(|k| Style::named(&k)).unwrap_or(saved.style);
    game.from = if saved.left_at > 0.0 { route::stops().len() } else { 0 };
    (tempomat.on, tempomat.kmh) = (saved.tempomat.0, saved.tempomat.1.clamp(Tempomat::SLOWEST, Tempomat::FASTEST));
    race.skill = Skill::ALL[saved.skill.min(2)];
    race.laps = saved.laps.clamp(1, 9);
    if let Some(laps) = std::env::var("RACING_LAPS").ok().and_then(|l| l.parse().ok()) {
        race.laps = laps;
    }
    *mood = match std::env::var("RACING_MOOD").as_deref() {
        Ok("afternoon") => Mood::Afternoon,
        Ok("sunset") => Mood::Sunset,
        Ok("rain") => Mood::Rain,
        _ => saved.mood,
    };
}

/// Screenshots and tours leave the player's settings alone.
fn scripted() -> bool {
    ["RACING_TOUR", "RACING_SCREENSHOT", "RACING_QUALITY", "RACING_MOOD", "RACING_LAPS", "RACING_LEVEL", "RACING_HANDLING"].into_iter().any(|v| std::env::var_os(v).is_some())
}

fn keep(graphics: Res<Graphics>, muted: Res<Muted>, game: Res<Game>, race: Res<Race>, mood: Res<Mood>, tempomat: Res<Tempomat>, mut last: Local<Option<Saved>>) {
    let now = Saved {
        quality: graphics.quality,
        fullscreen: graphics.fullscreen,
        muted: muted.0,
        paint: game.paint,
        skill: Skill::ALL.iter().position(|s| *s == race.skill).unwrap_or(1),
        laps: race.laps,
        mood: *mood,
        track: TRACKS[game.track].key.into(),
        left_at: game.left_at,
        style: game.style,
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
            camera.insert(Fxaa::default());
        } else {
            camera.remove::<Fxaa>();
        }
        if quality == Quality::Low {
            // The depth pass stays: without it, everything hidden behind
            // something else is lit for nothing.
            camera.remove::<(MotionBlur, MotionVectorPrepass, Bloom)>().insert(DepthPrepass);
        } else {
            camera.insert((MotionBlur { shutter_angle: 0.5, samples: if quality == Quality::High { 8 } else { 6 } }, Bloom { intensity: 0.05, ..Bloom::NATURAL }));
        }
    }
    let (size, cascades, far) = match quality {
        Quality::Low => (1024, 2, 90.0),
        Quality::Medium => (2048, 3, 150.0),
        Quality::High => (2048, 4, 190.0),
    };
    commands.insert_resource(DirectionalLightShadowMap { size });
    for sun in &suns {
        commands.entity(sun).insert(CascadeShadowConfigBuilder { num_cascades: cascades, maximum_distance: far, first_cascade_far_bound: 11.0, ..default() }.build());
    }
}

/// The view the shadow maps are sized for: about the widest the game uses.
const SHADOW_FOV: f32 = 86.0;

/// Shadow maps of one size, whatever the field of view does. Bevy sizes them
/// by the view, which here widens and narrows all the time with speed, boost
/// and braking: every shadow's edge was drawn on another grid each time, and
/// crawled.
fn steady_shadows(
    map: Res<DirectionalLightShadowMap>,
    views: Query<(Entity, &GlobalTransform, &Projection)>,
    mut suns: Query<(&GlobalTransform, &CascadeShadowConfig, &mut Cascades)>,
) {
    for (sun, config, mut cascades) in &mut suns {
        let world_from_light = Mat4::from_quat(sun.rotation());
        let light_from_world = world_from_light.transpose();
        for (view, slices) in &mut cascades.cascades {
            let Ok((_, camera, Projection::Perspective(lens))) = views.get(*view) else { continue };
            let across = Vec2::new(lens.aspect_ratio, 1.0) * (SHADOW_FOV / 2.0).to_radians().tan();
            let light_from_camera = light_from_world * camera.to_matrix();
            let mut near = config.minimum_distance;
            for (slice, &far) in slices.iter_mut().zip(&config.bounds) {
                *slice = cascade(near, far, across, map.size as f32, world_from_light, light_from_camera);
                near = far * (1.0 - config.overlap_proportion);
            }
        }
    }
}

/// One slice of the view, from `near` to `far`, `across` wide and high per
/// metre of distance; on whole texels of a grid that never changes.
fn cascade(near: f32, far: f32, across: Vec2, texels: f32, world_from_light: Mat4, light_from_camera: Mat4) -> Cascade {
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for distance in [near, far] {
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = light_from_camera.transform_point3(Vec3::new(x * across.x * distance, y * across.y * distance, -distance));
            (low, high) = (low.min(p), high.max(p));
        }
    }
    let wide = 2.0 * across.length() * far;
    let deep = (across * (far + near)).extend(far - near).length();
    let size = wide.max(deep).ceil();
    let texel = size / texels;
    let snap = |v: f32| (v / texel).floor() * texel;
    let centre = Vec3::new(snap((low.x + high.x) / 2.0), snap((low.y + high.y) / 2.0), high.z);
    let turn = world_from_light.transpose();
    let cascade_from_world = Mat4::from_cols(turn.x_axis, turn.y_axis, turn.z_axis, (-centre).extend(1.0));
    let clip_from_cascade = Mat4::from_cols(
        Vec4::new(2.0 / size, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / size, 0.0, 0.0),
        Vec4::new(0.0, 0.0, (high.z - low.z).recip(), 0.0),
        Vec4::new(0.0, 0.0, 1.0, 1.0),
    );
    Cascade {
        world_from_cascade: Mat4::from_cols(world_from_light.x_axis, world_from_light.y_axis, world_from_light.z_axis, world_from_light * centre.extend(1.0)),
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
        let sun = Mat4::from_quat(Transform::default().looking_to(Vec3::new(0.6, -0.5, -0.6), Vec3::Y).rotation);
        let of = |camera: Transform| cascade(0.1, 11.0, Vec2::new(1.6, 0.9), 2048.0, sun, sun.transpose() * camera.to_matrix());
        let first = of(Transform::from_xyz(400.0, 2.0, -100.0));
        // Where a fixed point falls on the grid's cells, in texels.
        let cell = |c: &Cascade| (c.clip_from_world.project_point3(Vec3::new(403.0, 0.0, -108.0)).xy() * 1024.0).rem_euclid(Vec2::ONE);
        for k in 1..40 {
            let k = k as f32;
            let now = of(Transform::from_xyz(400.0 + 0.013 * k, 2.0, -100.0 - 0.21 * k).with_rotation(Quat::from_rotation_y(0.01 * k)));
            assert_eq!(now.texel_size, first.texel_size);
            let off = (cell(&now) - cell(&first)).abs();
            let off = off.min(1.0 - off);
            assert!(off.max_element() < 0.02, "moved {off} of a texel at {k}");
        }
    }
}
