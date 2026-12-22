//! What the player chose, kept in `saves/settings.ron`: the graphics'
//! quality, full screen, sound, the car's paint, the rivals.

use bevy::{
    anti_alias::smaa::Smaa,
    camera::Hdr,
    core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass},
    light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, ShadowFilteringMethod},
    post_process::{bloom::Bloom, motion_blur::MotionBlur},
    prelude::*,
    window::{MonitorSelection, WindowMode},
};
use serde::{Deserialize, Serialize};

use crate::{game::Game, race::{Race, Skill}, sky::Mood, sound::Muted};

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
}

impl Default for Saved {
    fn default() -> Self {
        Self { quality: Quality::default(), fullscreen: false, muted: false, paint: 0, skill: 1, laps: 3, mood: Mood::default() }
    }
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Graphics>().add_systems(PreStartup, load).add_systems(Update, (keys, apply, keep).chain());
    }
}

fn load(mut graphics: ResMut<Graphics>, mut muted: ResMut<Muted>, mut game: ResMut<Game>, mut race: ResMut<Race>, mut mood: ResMut<Mood>) {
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
    ["RACING_TOUR", "RACING_SCREENSHOT", "RACING_QUALITY", "RACING_MOOD", "RACING_LAPS"].into_iter().any(|v| std::env::var_os(v).is_some())
}

fn keep(graphics: Res<Graphics>, muted: Res<Muted>, game: Res<Game>, race: Res<Race>, mood: Res<Mood>, mut last: Local<Option<Saved>>) {
    let now = Saved {
        quality: graphics.quality,
        fullscreen: graphics.fullscreen,
        muted: muted.0,
        paint: game.paint,
        skill: Skill::ALL.iter().position(|s| *s == race.skill).unwrap_or(1),
        laps: race.laps,
        mood: *mood,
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
    mut done: Local<Option<Graphics>>,
) {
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
        camera.insert((Hdr, if quality == Quality::High { Msaa::Sample4 } else { Msaa::Off }));
        camera.insert(if quality == Quality::High { ShadowFilteringMethod::Gaussian } else { ShadowFilteringMethod::Hardware2x2 });
        if quality == Quality::Medium {
            camera.insert(Smaa::default());
        } else {
            camera.remove::<Smaa>();
        }
        if quality == Quality::Low {
            // The depth pass stays: without it, everything hidden behind
            // something else is lit for nothing.
            camera.remove::<(MotionBlur, MotionVectorPrepass, Bloom)>().insert(DepthPrepass);
        } else {
            camera.insert((MotionBlur { shutter_angle: 0.5, samples: 2 }, Bloom { intensity: 0.05, ..Bloom::NATURAL }));
        }
    }
    let (size, cascades, far) = match quality {
        Quality::Low => (1024, 2, 90.0),
        Quality::Medium => (2048, 3, 150.0),
        Quality::High => (2048, 4, 190.0),
    };
    commands.insert_resource(DirectionalLightShadowMap { size });
    for sun in &suns {
        commands.entity(sun).insert(CascadeShadowConfigBuilder { num_cascades: cascades, maximum_distance: far, first_cascade_far_bound: 14.0, ..default() }.build());
    }
}
