//! The sky and its light, in a few moods, worked out into a cube map at
//! startup and when the mood changes. The same sky lights the scene: blurred copies
//! of it are the ambient light and the reflections in paint and glass, and
//! its colour at the horizon is the haze things fade into.
//!
//! On the autobahn it changes all the time with the hour and the weather (see
//! `weather`). There the sky is a dome with a shader of its own (`sky.wesl`),
//! every colour a mixture of the hours', and the blurred copies are worked out
//! anew every few seconds, on another thread.

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    camera::{Hdr, visibility::NoFrustumCulling},
    core_pipeline::Skybox,
    light::{CascadeShadowConfigBuilder, EnvironmentMapLight, NotShadowCaster},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{DistanceFog, FogFalloff, MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::{
        render_resource::{AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
        view::{ColorGrading, ColorGradingGlobal, ColorGradingSection},
    },
    shader::ShaderRef,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use serde::{Deserialize, Serialize};

use crate::{
    autobahn::Road,
    car::RoadGrip,
    level::{self, Build, Level},
    particles::Stays,
    textures::{self, fbm, hash, noise},
    weather::Weather,
};

/// cd/m² for a radiance of 1 here: what the camera's default exposure
/// shows as 1.
const UNIT: f32 = 1000.0;
const SKY_SIZE: usize = 1024;

#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Mood {
    #[default]
    Afternoon,
    Sunset,
    /// Overcast, the road wet.
    Rain,
    /// Floodlights along the road, a moon, and the cars' own lamps.
    Night,
}

impl Mood {
    pub const ALL: [Mood; 4] = [Mood::Afternoon, Mood::Sunset, Mood::Rain, Mood::Night];

    /// How well the road holds.
    pub fn grip(self) -> f32 {
        if self == Mood::Rain { 0.86 } else { 1.0 }
    }
}

/// A mood in numbers; colours are linear.
#[derive(Clone, Copy)]
struct Air {
    /// Toward the sun.
    sun: Vec3,
    /// Its light on the ground, lx, and its colour.
    lux: f32,
    light: Vec3,
    zenith: Vec3,
    middle: Vec3,
    /// The horizon away from the sun and under it.
    haze: Vec3,
    haze_sun: Vec3,
    /// The glow round the sun, and its disc.
    glow: Vec3,
    disc: f32,
    cloud_lit: Vec3,
    cloud_dark: Vec3,
    /// How much of the sky is free of clouds, around a half.
    clear: f32,
    /// The ground, as the underside of things sees it.
    ground: Vec3,
    visibility: f32,
    /// How far the clouds have drifted.
    drift: Vec2,
}

impl Mood {
    fn air(self) -> Air {
        match self {
            // Behind and to the left of the grid, 31° up.
            Mood::Afternoon => Air {
                sun: Vec3::new(-0.62, 0.52, 0.6).normalize(),
                lux: 11_500.0,
                light: Vec3::new(1.0, 0.86, 0.68),
                zenith: Vec3::new(0.085, 0.21, 0.52),
                middle: Vec3::new(0.22, 0.40, 0.72),
                haze: Vec3::new(0.50, 0.60, 0.74),
                haze_sun: Vec3::new(0.86, 0.76, 0.66),
                glow: Vec3::new(1.0, 0.82, 0.6),
                disc: 1.0,
                cloud_lit: Vec3::new(1.55, 1.42, 1.24),
                cloud_dark: Vec3::new(0.52, 0.58, 0.70),
                clear: 0.52,
                ground: Vec3::new(0.17, 0.19, 0.11),
                visibility: 5200.0,
                drift: Vec2::ZERO,
            },
            // Low over the end of the start straight.
            Mood::Sunset => Air {
                sun: Vec3::new(0.42, 0.155, -0.90).normalize(),
                lux: 8_500.0,
                light: Vec3::new(1.0, 0.56, 0.26),
                zenith: Vec3::new(0.055, 0.095, 0.26),
                middle: Vec3::new(0.24, 0.24, 0.40),
                haze: Vec3::new(0.42, 0.34, 0.42),
                haze_sun: Vec3::new(1.35, 0.62, 0.26),
                glow: Vec3::new(1.5, 0.72, 0.26),
                disc: 1.0,
                cloud_lit: Vec3::new(1.45, 0.72, 0.42),
                cloud_dark: Vec3::new(0.26, 0.21, 0.30),
                clear: 0.50,
                ground: Vec3::new(0.10, 0.08, 0.06),
                visibility: 3600.0,
                drift: Vec2::ZERO,
            },
            Mood::Rain => Air {
                sun: Vec3::new(-0.45, 0.80, 0.40).normalize(),
                lux: 2_300.0,
                light: Vec3::new(0.90, 0.95, 1.0),
                zenith: Vec3::new(0.30, 0.34, 0.39),
                middle: Vec3::new(0.40, 0.44, 0.49),
                haze: Vec3::new(0.46, 0.50, 0.55),
                haze_sun: Vec3::new(0.52, 0.55, 0.58),
                glow: Vec3::new(0.28, 0.28, 0.28),
                disc: 0.0,
                cloud_lit: Vec3::new(0.62, 0.65, 0.69),
                cloud_dark: Vec3::new(0.17, 0.195, 0.23),
                clear: 0.30,
                ground: Vec3::new(0.09, 0.10, 0.08),
                visibility: 1500.0,
                drift: Vec2::ZERO,
            },
            // The moon stands where the sun does in the afternoon, lower and
            // over the end of the start straight.
            Mood::Night => Air { sun: Vec3::new(0.50, 0.42, -0.76).normalize(), lux: MOONLIGHT.0, light: MOONLIGHT.1, clear: 0.56, ..night() },
        }
    }
}

/// The air of a clear night, without its moon. It is brighter than nights
/// are: the eye gets used to it, a screen does not.
fn night() -> Air {
    let v = Vec3::new;
    Air {
        lux: 0.0,
        light: v(1.0, 0.36, 0.12),
        zenith: v(0.0040, 0.0070, 0.0175),
        middle: v(0.0085, 0.0130, 0.0270),
        haze: v(0.0210, 0.0270, 0.0420),
        haze_sun: v(0.0220, 0.0275, 0.0420),
        glow: Vec3::ZERO,
        disc: 0.0,
        cloud_lit: v(0.0330, 0.0390, 0.0530),
        cloud_dark: v(0.0090, 0.0110, 0.0165),
        ground: v(0.0050, 0.0055, 0.0055),
        visibility: 4800.0,
        ..Mood::Sunset.air()
    }
}

/// Air by the sun's height in degrees, on a clear day.
fn hours() -> [(f32, Air); 8] {
    let v = Vec3::new;
    let (sunset, afternoon) = (Mood::Sunset.air(), Mood::Afternoon.air());
    let night = night();
    let dusk = Air {
        zenith: v(0.011, 0.020, 0.052),
        middle: v(0.032, 0.046, 0.092),
        haze: v(0.066, 0.070, 0.108),
        haze_sun: v(0.32, 0.165, 0.105),
        glow: v(0.10, 0.05, 0.03),
        cloud_lit: v(0.11, 0.080, 0.090),
        cloud_dark: v(0.022, 0.024, 0.037),
        ground: v(0.014, 0.014, 0.014),
        visibility: 4200.0,
        ..night
    };
    let gone = Air {
        zenith: v(0.030, 0.055, 0.16),
        middle: v(0.12, 0.13, 0.24),
        haze: v(0.22, 0.19, 0.26),
        haze_sun: v(1.05, 0.42, 0.17),
        glow: v(1.1, 0.46, 0.16),
        disc: 1.0,
        cloud_lit: v(1.0, 0.42, 0.26),
        cloud_dark: v(0.13, 0.11, 0.17),
        ground: v(0.050, 0.043, 0.036),
        visibility: 3700.0,
        ..dusk
    };
    let low = Air {
        lux: 3_800.0,
        light: v(1.0, 0.42, 0.16),
        zenith: v(0.042, 0.075, 0.21),
        middle: v(0.18, 0.19, 0.32),
        haze: v(0.33, 0.27, 0.35),
        haze_sun: v(1.30, 0.55, 0.22),
        glow: v(1.5, 0.66, 0.22),
        cloud_lit: v(1.4, 0.62, 0.36),
        cloud_dark: v(0.20, 0.165, 0.245),
        ground: v(0.080, 0.065, 0.050),
        ..gone
    };
    let morning = Air {
        lux: 10_500.0,
        light: v(1.0, 0.74, 0.50),
        zenith: v(0.070, 0.16, 0.42),
        middle: v(0.23, 0.34, 0.60),
        haze: v(0.47, 0.50, 0.62),
        haze_sun: v(1.0, 0.72, 0.50),
        glow: v(1.2, 0.80, 0.46),
        cloud_lit: v(1.5, 1.15, 0.90),
        cloud_dark: v(0.42, 0.44, 0.54),
        ground: v(0.14, 0.145, 0.090),
        visibility: 4500.0,
        ..low
    };
    let noon = Air {
        lux: 13_000.0,
        light: v(1.0, 0.93, 0.82),
        zenith: v(0.075, 0.20, 0.54),
        middle: v(0.20, 0.39, 0.74),
        haze: v(0.52, 0.64, 0.78),
        haze_sun: v(0.74, 0.76, 0.76),
        glow: v(0.90, 0.85, 0.75),
        cloud_lit: v(1.60, 1.55, 1.45),
        cloud_dark: v(0.55, 0.61, 0.72),
        ground: v(0.18, 0.20, 0.11),
        ..afternoon
    };
    [(-14.0, night), (-6.0, dusk), (-1.0, gone), (3.0, low), (8.9, sunset), (18.0, morning), (31.3, afternoon), (60.0, noon)]
}

impl Air {
    /// Part of the way from this to another.
    fn mix(&self, b: &Air, f: f32) -> Air {
        let (v, n) = (|x: Vec3, y: Vec3| x.lerp(y, f), |x: f32, y: f32| x + (y - x) * f);
        Air {
            sun: self.sun,
            lux: n(self.lux, b.lux),
            light: v(self.light, b.light),
            zenith: v(self.zenith, b.zenith),
            middle: v(self.middle, b.middle),
            haze: v(self.haze, b.haze),
            haze_sun: v(self.haze_sun, b.haze_sun),
            glow: v(self.glow, b.glow),
            disc: n(self.disc, b.disc),
            cloud_lit: v(self.cloud_lit, b.cloud_lit),
            cloud_dark: v(self.cloud_dark, b.cloud_dark),
            clear: n(self.clear, b.clear),
            ground: v(self.ground, b.ground),
            visibility: n(self.visibility, b.visibility),
            drift: self.drift,
        }
    }

    /// How bright it is, roughly.
    fn bright(&self) -> f32 {
        (self.zenith + self.middle + self.haze).element_sum() / 9.0
    }

    /// The air at this hour in this weather.
    fn of(weather: &Weather) -> Air {
        let hours = hours();
        let high = weather.height();
        let i = hours.partition_point(|h| h.0 <= high).clamp(1, hours.len() - 1);
        let ((from, a), (to, b)) = (&hours[i - 1], &hours[i]);
        let fine = a.mix(b, ((high - from) / (to - from)).clamp(0.0, 1.0));
        // Under clouds everything is as grey as on a rainy day, and as bright
        // as the hour lets it be.
        let (grey, day) = (Mood::Rain.air(), fine.bright() / Mood::Afternoon.air().bright());
        let dull = day * (1.0 - 0.28 * weather.rain);
        let grey = Air {
            lux: fine.lux * 0.2 * (1.0 - 0.4 * weather.rain),
            light: grey.light.lerp(fine.light, 0.3),
            zenith: grey.zenith * dull,
            middle: grey.middle * dull,
            haze: grey.haze * dull,
            haze_sun: grey.haze_sun * dull,
            glow: grey.glow * dull,
            cloud_lit: grey.cloud_lit * dull,
            cloud_dark: grey.cloud_dark * dull,
            ground: grey.ground * dull,
            visibility: 3400.0 - 2100.0 * weather.rain,
            ..grey
        };
        let mut air = fine.mix(&grey, smoothstep(0.55, 0.97, weather.cover));
        // Few clouds first, ever more of them, then one.
        air.clear = 0.70 - 0.40 * weather.cover;
        // Mist hides the far, then the sky as well.
        let veil = 0.85 * weather.mist;
        let white = Vec3::splat(air.haze.element_sum() / 3.0) * 1.05;
        for color in [&mut air.haze, &mut air.haze_sun] {
            *color = color.lerp(white, 0.7 * veil);
        }
        for color in [&mut air.middle, &mut air.zenith, &mut air.cloud_lit, &mut air.cloud_dark] {
            *color = color.lerp(air.haze, veil);
        }
        air.glow *= 1.0 - veil;
        air.lux *= 1.0 - 0.75 * veil;
        air.disc *= 1.0 - veil;
        air.visibility = 1.0 / ((1.0 - weather.mist) / air.visibility + weather.mist / 380.0);
        (air.sun, air.drift) = (weather.sun, weather.drift);
        air
    }
}

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        let path = std::path::Path::new("fahrgefuehl/sky.wesl");
        app.world().resource::<EmbeddedAssetRegistry>().insert_asset(path.into(), path, include_bytes!("sky.wesl"));
        // Everything ambient comes from the sky.
        app.insert_resource(GlobalAmbientLight { brightness: 0.0, ..default() })
            .init_resource::<Mood>()
            .init_resource::<Shelter>()
            .add_plugins(MaterialPlugin::<Dome>::default())
            .add_systems(Startup, light)
            .add_systems(Build, raise.run_if(level::at(Level::Autobahn)))
            .add_systems(Update, (hang.run_if(not(resource_exists::<Road>)), live.run_if(resource_exists::<Road>)))
            .add_systems(PostUpdate, along.after(crate::view::chase).before(TransformSystems::Propagate));
    }
}

/// How far the camera is inside a tunnel, 0 to 1: there the sky's light goes
/// out and the lamps' takes over.
#[derive(Resource, Default)]
pub struct Shelter(pub f32);

/// The sky's colours as the shader wants them.
#[derive(ShaderType, Clone, Copy, Default, Debug)]
struct Heaven {
    sun: Vec4,
    moon: Vec4,
    light: Vec4,
    zenith: Vec4,
    middle: Vec4,
    haze: Vec4,
    haze_sun: Vec4,
    glow: Vec4,
    cloud_lit: Vec4,
    cloud_dark: Vec4,
    drift: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Dome {
    #[uniform(0)]
    heaven: Heaven,
    #[texture(1)]
    #[sampler(2)]
    noise: Handle<Image>,
}

impl Material for Dome {
    fn fragment_shader() -> ShaderRef {
        "embedded://fahrgefuehl/sky.wesl".into()
    }

    fn enable_shadows() -> bool {
        false
    }

    /// It is seen from inside.
    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// The dome over the camera.
#[derive(Component)]
struct Over;

/// Just behind everything else there is.
const DOME: f32 = 4900.0;

fn raise(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut domes: ResMut<Assets<Dome>>, mut images: ResMut<Assets<Image>>) {
    const TILE: usize = 1024;
    const PERIOD: f32 = 16.0;
    let clouds = textures::tiling(TILE, false, |x, y| {
        let p = Vec2::new(x as f32, y as f32) / TILE as f32 * PERIOD;
        [fbm(p.x, p.y, 16, 5, 21), noise(p.x, p.y, 16, 11), noise(p.x, p.y, 16, 12), noise(p.x / 4.0, p.y / 4.0, 4, 5)]
    });
    let dome = domes.add(Dome { heaven: Heaven::default(), noise: images.add(clouds) });
    commands.spawn((Name::new("Sky"), Over, Stays, Mesh3d(meshes.add(Sphere::new(DOME).mesh().uv(64, 32))), MeshMaterial3d(dome), Transform::default(), NoFrustumCulling, NotShadowCaster));
}

fn along(camera: Single<&Transform, (With<Camera3d>, Without<Over>)>, mut domes: Query<&mut Transform, With<Over>>) {
    for mut dome in &mut domes {
        dome.translation = camera.translation;
    }
}

/// How often the light the sky gives is worked out anew, and shadows move, s.
/// They move in steps: ever turning, their edges would crawl.
const EVERY: f32 = 4.0;

/// The moonlight, lx, and its colour.
const MOONLIGHT: (f32, Vec3) = (800.0, Vec3::new(0.62, 0.76, 1.0));

type Baked = (Image, Image, f32);

#[derive(Default)]
struct Living {
    baking: Option<Task<Baked>>,
    since: f32,
    /// How bright the sky was that lights the scene; nothing before the first.
    bright: Option<f32>,
    /// What time it was then, h.
    time: f64,
    /// Which way it is over, and for how many frames that is new.
    over: Option<usize>,
    new: u8,
}

/// The sky, its light and its haze at every moment.
fn live(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    (weather, road): (Res<Weather>, Option<Res<Road>>),
    shelter: Res<Shelter>,
    cameras: Query<Entity, With<Camera3d>>,
    skies: Query<(), With<Skybox>>,
    mut suns: Query<(&mut DirectionalLight, &mut Transform)>,
    mut domes: ResMut<Assets<Dome>>,
    mut images: ResMut<Assets<Image>>,
    mut maps: Query<&mut EnvironmentMapLight, With<Camera3d>>,
    mut state: Local<Living>,
) {
    // The weather begins with the road, a frame later.
    if cameras.is_empty() || !weather.lives() {
        return;
    }
    let air = Air::of(&weather);
    let bake = move || {
        let (_, diffuse, specular) = bake(&air, 0, 128, false);
        (diffuse, specular, air.bright())
    };
    // On coming here, or when a new drive begins at another hour: at once.
    let first = state.bright.is_none() || !skies.is_empty() || (weather.time - state.time).abs() > 0.1;
    if first {
        *state = Living::default();
    }
    state.time = weather.time;
    state.since += time.delta_secs();
    // Onto another way: north is somewhere else there. The sun at once, once
    // the weather knows; what lights the scene in the background.
    let over = road.map(|r| r.index());
    if over != state.over {
        (state.over, state.new, state.baking, state.since) = (over, 3, None, 0.0);
    }
    if state.new > 0 {
        state.new -= 1;
        if state.new == 0 {
            state.since = EVERY + 1.0;
        }
    }
    let mut fresh = first.then(bake);
    if let Some(done) = state.baking.as_mut().and_then(|task| block_on(poll_once(task))) {
        state.baking = None;
        fresh = Some(done);
    }
    if state.baking.is_none() && state.since > EVERY {
        state.since = 0.0;
        state.baking = Some(AsyncComputeTaskPool::get().spawn(async move { bake() }));
    }

    let color = |v: Vec3| Color::linear_rgb(v.x, v.y, v.z);
    // The sun, or the moon once the sun is gone; both are out in between.
    let day = weather.height() > -1.0;
    let clear = 1.0 - 0.92 * smoothstep(0.45, 0.95, weather.cover).max(weather.mist * 0.8);
    let moon = smoothstep(0.02, 0.2, weather.moon.y) * (1.0 - smoothstep(-9.0, -4.0, weather.height())) * clear;
    let (toward, lux, light) = if day { (weather.sun, air.lux, air.light) } else { (weather.moon, MOONLIGHT.0 * moon, MOONLIGHT.1) };
    for (mut sun, mut transform) in &mut suns {
        sun.illuminance = lux * look("sun", 1.0);
        sun.color = color(light);
        if fresh.is_some() || state.new > 0 {
            *transform = Transform::default().looking_to(-toward, Vec3::Y);
        }
    }

    if let Some((diffuse, specular, bright)) = fresh {
        state.bright = Some(bright);
        let (diffuse, specular) = (images.add(diffuse), images.add(specular));
        for camera in &cameras {
            let mut camera = commands.entity(camera);
            if first {
                camera.remove::<Skybox>().insert((Hdr, EnvironmentMapLight { diffuse_map: diffuse.clone(), specular_map: specular.clone(), intensity: UNIT, ..default() }, grading()));
            } else {
                for mut map in &mut maps {
                    (map.diffuse_map, map.specular_map) = (diffuse.clone(), specular.clone());
                }
            }
        }
    }
    // Between two of them it gets brighter or darker smoothly. In a tunnel it
    // is always the same.
    let (bright, was) = (air.bright(), state.bright.unwrap_or(1.0));
    let inside = 0.48 * Mood::Afternoon.air().bright();
    let intensity = UNIT * look("ambient", 1.0) * (bright + (inside - bright) * shelter.0) / was;
    for mut map in &mut maps {
        map.intensity = intensity;
    }
    for camera in &cameras {
        commands.entity(camera).insert(air.fog());
    }

    let v = |c: Vec3| c.extend(1.0);
    let stars = (1.0 - smoothstep(-12.0, -5.0, weather.height())) * (1.0 - 0.9 * weather.mist);
    let heaven = Heaven {
        sun: weather.sun.extend(air.disc * smoothstep(-1.5, 0.5, weather.height())),
        moon: weather.moon.extend((1.0 - 0.75 * weather.daylight()) * smoothstep(-0.01, 0.05, weather.moon.y) * (1.0 - weather.mist)),
        light: v(air.light),
        zenith: v(air.zenith),
        middle: v(air.middle),
        haze: v(air.haze),
        haze_sun: v(air.haze_sun),
        glow: v(air.glow),
        cloud_lit: v(air.cloud_lit),
        cloud_dark: v(air.cloud_dark),
        drift: Vec4::new(weather.drift.x.rem_euclid(16.0), weather.drift.y.rem_euclid(16.0), air.clear, stars),
    };
    for (_, dome) in domes.iter_mut() {
        dome.heaven = heaven;
    }
}

/// The colour of far mountains: white by day, the haze's later.
pub fn far_light(weather: &Weather) -> Color {
    let tint = Air::of(weather).haze / Mood::Afternoon.air().haze;
    Color::linear_rgb(tint.x.min(1.2), tint.y.min(1.1), tint.z.min(1.1))
}

/// How far one sees, m.
pub fn sight(weather: &Weather) -> f32 {
    Air::of(weather).visibility
}

fn light(mut commands: Commands) {
    commands.spawn((
        DirectionalLight { shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder { maximum_distance: 190.0, first_cascade_far_bound: 14.0, ..default() }.build(),
    ));
}

/// Gives the camera the sky, its light and its haze, and the sun its place.
fn hang(
    mut commands: Commands,
    mood: Res<Mood>,
    cameras: Query<Entity, With<Camera3d>>,
    skies: Query<(), With<Skybox>>,
    mut suns: Query<(&mut DirectionalLight, &mut Transform)>,
    mut images: ResMut<Assets<Image>>,
    mut done: Local<Option<Mood>>,
) {
    // Back from the autobahn: another sky hung there.
    if (*done == Some(*mood) && !skies.is_empty()) || cameras.is_empty() {
        return;
    }
    *done = Some(*mood);
    commands.insert_resource(RoadGrip(mood.grip()));
    let air = mood.air();
    let (sky, diffuse, specular) = bake(&air, SKY_SIZE, 256, *mood == Mood::Night);
    let sky = sky.unwrap_or_default();
    let (sky, diffuse, specular) = (images.add(sky), images.add(diffuse), images.add(specular));
    let color = |v: Vec3| Color::linear_rgb(v.x, v.y, v.z);
    for (mut sun, mut transform) in &mut suns {
        sun.illuminance = air.lux * look("sun", 1.0);
        sun.color = color(air.light);
        *transform = Transform::default().looking_to(-air.sun, Vec3::Y);
    }
    for camera in &cameras {
        commands.entity(camera).insert((
            Hdr,
            Skybox { image: Some(sky.clone()), brightness: UNIT, ..default() },
            EnvironmentMapLight { diffuse_map: diffuse.clone(), specular_map: specular.clone(), intensity: UNIT * look("ambient", 1.0), ..default() },
            air.fog(),
            grading(),
        ));
    }
}

/// The tonemapper pales and flattens; give some back.
fn grading() -> ColorGrading {
    ColorGrading {
        global: ColorGradingGlobal { exposure: look("exposure", 0.3), post_saturation: look("saturation", 1.10), ..default() },
        shadows: ColorGradingSection { contrast: look("dark", 1.0), ..default() },
        midtones: ColorGradingSection { contrast: look("contrast", 1.0), ..default() },
        highlights: ColorGradingSection { contrast: look("bright", 1.0), ..default() },
    }
}

impl Air {
    /// The haze near the horizon, looking along `dir`.
    fn horizon(&self, dir: Vec3) -> Vec3 {
        let toward = dir.dot(self.sun.with_y(0.0).normalize()) * 0.5 + 0.5;
        self.haze.lerp(self.haze_sun, toward.powi(3))
    }

    fn fog(&self) -> DistanceFog {
        let color = |v: Vec3| Color::linear_rgb(v.x, v.y, v.z);
        DistanceFog {
            color: color(self.horizon(Vec3::NEG_Z.lerp(-self.sun, 0.7).with_y(0.0).normalize_or(Vec3::NEG_Z))),
            directional_light_color: color(self.haze_sun).with_alpha(0.035 * self.disc),
            directional_light_exponent: 10.0,
            falloff: FogFalloff::from_visibility_squared(self.visibility),
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much cloud there is over a point of the cloud layer, 0 to 1.
fn cloud(p: Vec2, clear: f32) -> f32 {
    // Bend the noise with itself, so the clouds billow instead of blotch.
    let bend = Vec2::new(noise(p.x * 0.9 + 7.0, p.y * 0.9, 0, 11), noise(p.x * 0.9, p.y * 0.9 + 3.0, 0, 12)) - 0.5;
    let q = p + bend * 0.7;
    let cover = clear + 0.16 * (noise(p.x * 0.23, p.y * 0.23, 0, 5) - 0.5);
    smoothstep(cover, cover + 0.24, fbm(q.x, q.y, 0, 6, 21))
}

/// The sky's light from direction `dir`, without the sun's disc.
fn radiance(air: &Air, dir: Vec3) -> Vec3 {
    let up = dir.y.max(0.0);
    let toward = dir.dot(air.sun).max(0.0);
    let (zenith, middle) = (air.zenith, air.middle);
    let haze = air.horizon(Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::NEG_Z));
    let mut color = middle.lerp(zenith, smoothstep(0.1, 0.9, up)).lerp(haze, (-up * 7.5).exp());
    color += air.glow * (0.16 * toward.powi(6) + 0.35 * toward.powi(48) + 1.6 * toward.powi(700));

    if up > 0.015 {
        let p = Vec2::new(dir.x, dir.z) / (up + 0.09) * 1.15 + Vec2::new(3.1, 8.4) + air.drift;
        let density = cloud(p, air.clear);
        if density > 0.0 {
            // Lit from the sun's side: what lies between here and there.
            let step = Vec2::new(air.sun.x, air.sun.z).normalize() * 0.11;
            let shade = (0.55 * cloud(p + step, air.clear) + 0.45 * cloud(p + step * 2.4, air.clear)) * density.sqrt();
            let lit = air.cloud_lit * (1.0 + 0.9 * toward.powi(10));
            let body = lit.lerp(air.cloud_dark, (shade * 0.95).min(1.0));
            // Far clouds sink into the haze.
            let near = smoothstep(0.015, 0.22, up);
            color = color.lerp(body.lerp(haze, 1.0 - near), density * 0.94 * (0.25 + 0.75 * near));
        }
    }
    if dir.y < 0.0 {
        color = haze;
    }
    color
}

/// The stars and the moon, where no cloud is before them: as `sky.wesl` has
/// them.
fn by_night(air: &Air, dir: Vec3) -> Vec3 {
    if dir.y <= 0.0 {
        return Vec3::ZERO;
    }
    let p = Vec2::new(dir.x, dir.z) / (dir.y + 0.09) * 1.15 + Vec2::new(3.1, 8.4) + air.drift;
    let free = (1.0 - cloud(p, air.clear)).powi(2) * smoothstep(0.0, 0.25, dir.y);
    // One star at most in each cell of a grid on the cube round one.
    let (face, i) = texel(dir, STARS);
    let (x, y) = ((i % STARS) as i32, (i / STARS) as i32);
    let r = |k: u32| hash(x, y, 900 + 10 * face as u32 + k);
    let mut light = Vec3::ZERO;
    if r(0) < 0.16 {
        let at = direction(face, (x as f32 + 0.2 + 0.6 * r(1)) / STARS as f32 * 2.0 - 1.0, (y as f32 + 0.2 + 0.6 * r(2)) / STARS as f32 * 2.0 - 1.0);
        // A single texel: anything wider is a pebble.
        if texel(at, SKY_SIZE) == texel(dir, SKY_SIZE) {
            light += Vec3::new(0.8 + 0.4 * r(3), 0.95, 1.25 - 0.4 * r(3)) * (0.18 + 2.6 * r(4).powi(6));
        }
    }
    // The moon, with its seas, and a veil of light round it.
    let toward = dir.dot(air.sun);
    let disc = smoothstep(1.0, 0.86, dir.distance(air.sun) / 0.016);
    if disc > 0.0 {
        let (a, b) = across(air.sun);
        let q = Vec2::new(dir.dot(a), dir.dot(b)) * 120.0;
        light = light.lerp(Vec3::new(1.0, 0.98, 0.90) * (2.6 - 1.5 * smoothstep(0.42, 0.68, fbm(q.x + 5.0, q.y + 5.0, 0, 3, 77))), disc);
    }
    light += Vec3::new(0.62, 0.76, 1.0) * (0.030 * toward.max(0.0).powi(60) + 0.10 * toward.max(0.0).powi(900));
    light * free
}

/// Cells for stars along each edge of a face.
const STARS: usize = 60;

/// What a surface sees: the sky down to a line of trees and hills, sunlit
/// ground before them, and the road all round. It is this dark band under the
/// bright sky that makes paint look like paint.
fn surroundings(air: &Air, dir: Vec3) -> Vec3 {
    let turn = dir.x.atan2(dir.z);
    // Tree tops against the sky, higher here and lower there.
    let ring = |scale: f32, seed: u32| noise((turn / TAU + 0.5) * scale, 0.5, scale as i32, seed);
    let top = 0.022 + 0.085 * ring(9.0, 61) * ring(23.0, 62) + 0.030 * ring(110.0, 63);
    let trees = air.ground * Vec3::new(0.30, 0.36, 0.30) * (0.7 + 0.6 * ring(170.0, 64));
    let haze = air.horizon(Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::NEG_Z));
    let color = radiance(air, dir).lerp(trees.lerp(haze, 0.16), smoothstep(top + 0.012, top - 0.004, dir.y));
    let road = Vec3::splat(air.ground.element_sum() / 3.0) * Vec3::new(1.12, 1.10, 1.06);
    color.lerp(air.ground, smoothstep(0.004, -0.02, dir.y)).lerp(road, smoothstep(-0.05, -0.14, dir.y))
}

/// `RACING_LOOK="sun=1.2,contrast=1.1"`: other numbers for light and colour
/// than the usual ones, to try without building.
pub fn look(name: &str, usual: f32) -> f32 {
    let wanted = std::env::var("RACING_LOOK").unwrap_or_default();
    wanted.split(',').filter_map(|n| n.split_once('=')).find(|n| n.0.trim() == name).and_then(|n| n.1.trim().parse().ok()).unwrap_or(usual)
}

/// The world direction of a cube map's texel, `u` and `v` from −1 to 1.
/// (Cube maps are left-handed: z is mirrored.)
fn direction(face: usize, u: f32, v: f32) -> Vec3 {
    let d = match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    };
    Vec3::new(d.x, d.y, -d.z).normalize()
}

/// The texel of a cube face `size` wide that a world direction falls in.
fn texel(dir: Vec3, size: usize) -> (usize, usize) {
    let d = Vec3::new(dir.x, dir.y, -dir.z);
    let a = d.abs();
    let (face, u, v) = if a.x >= a.y && a.x >= a.z {
        if d.x > 0.0 { (0, -d.z / a.x, -d.y / a.x) } else { (1, d.z / a.x, -d.y / a.x) }
    } else if a.y >= a.z {
        if d.y > 0.0 { (2, d.x / a.y, d.z / a.y) } else { (3, d.x / a.y, -d.z / a.y) }
    } else if d.z > 0.0 {
        (4, d.x / a.z, -d.y / a.z)
    } else {
        (5, -d.x / a.z, -d.y / a.z)
    };
    let at = |t: f32| (((t * 0.5 + 0.5) * size as f32) as usize).min(size - 1);
    (face, at(v) * size + at(u))
}

type Faces = Vec<Vec<Vec3>>;

/// Six faces of `size`², each worked out on its own thread.
fn faces(size: usize, light: impl Fn(Vec3) -> Vec3 + Sync) -> Faces {
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..6)
            .map(|face| {
                let light = &light;
                scope.spawn(move || {
                    let at = |i: usize| (i as f32 + 0.5) / size as f32 * 2.0 - 1.0;
                    (0..size * size).map(|i| light(direction(face, at(i % size), at(i / size)))).collect()
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    })
}

fn halved(faces: &Faces, size: usize) -> Faces {
    let half = size / 2;
    let shrink = |f: &Vec<Vec3>| {
        (0..half * half)
            .map(|i| {
                let k = 2 * (i / half) * size + 2 * (i % half);
                (f[k] + f[k + 1] + f[k + size] + f[k + size + 1]) / 4.0
            })
            .collect()
    };
    faces.iter().map(shrink).collect()
}

/// Two axes across `n`.
fn across(n: Vec3) -> (Vec3, Vec3) {
    n.any_orthonormal_pair()
}

/// The sky for looking at, `wide` texels a side (or none), and blurred for
/// diffuse and, from `sharp` texels on, for ever rougher specular reflections.
/// With `stars`, and a moon where the sun is by day.
fn bake(air: &Air, wide: usize, sharp: usize, stars: bool) -> (Option<Image>, Image, Image) {
    let sky = (wide > 0).then(|| {
        faces(wide, |d| {
            let disc = smoothstep(0.99990, 0.99996, d.dot(air.sun));
            let above = if stars { by_night(air, d) } else { Vec3::ZERO };
            radiance(air, d) + air.light * 60.0 * air.disc * disc + above
        })
    });

    let mut pyramid = vec![faces(sharp, |d| surroundings(air, d))];
    let mut size = sharp;
    while size > 4 {
        pyramid.push(halved(pyramid.last().unwrap(), size));
        size /= 2;
    }
    // Specular: each mip blurred with its roughness' own highlight shape.
    let levels = pyramid.len();
    let specular: Vec<Faces> = (0..levels)
        .map(|m| {
            if m == 0 {
                return pyramid[0].clone();
            }
            let roughness = m as f32 / (levels - 1) as f32;
            let a2 = roughness.powi(4);
            // Samples from a coarser copy: fewer are enough.
            let source = (m + 1).min(levels - 2);
            let (from, from_size) = (&pyramid[source], sharp >> source);
            faces(sharp >> m, |n| {
                let (x, y) = across(n);
                let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
                const COUNT: u32 = 96;
                for k in 0..COUNT {
                    let e = (k as f32 + 0.5) / COUNT as f32;
                    let phi = TAU * (k as f32 * 0.618_034).fract();
                    let cos = ((1.0 - e) / (1.0 + (a2 - 1.0) * e)).sqrt();
                    let sin = (1.0 - cos * cos).sqrt();
                    let h = x * (sin * phi.cos()) + y * (sin * phi.sin()) + n * cos;
                    let l = 2.0 * n.dot(h) * h - n;
                    let w = n.dot(l);
                    if w > 0.0 {
                        let (face, i) = texel(l, from_size);
                        sum += from[face][i] * w;
                        weight += w;
                    }
                }
                sum / weight
            })
        })
        .collect();
    // Diffuse: every direction's light by its cosine.
    let coarse = levels - 3;
    let source = &pyramid[coarse];
    let from_size = sharp >> coarse;
    let diffuse = faces(16, |n| {
        let (x, y) = across(n);
        let mut sum = Vec3::ZERO;
        const RINGS: u32 = 12;
        const SPOKES: u32 = 24;
        for r in 0..RINGS {
            let e = (r as f32 + 0.5) / RINGS as f32;
            let (sin, cos) = (e.sqrt(), (1.0 - e).sqrt());
            for s in 0..SPOKES {
                let phi = 2.0 * PI * (s as f32 + 0.5 * (r % 2) as f32) / SPOKES as f32;
                let (face, i) = texel(x * (sin * phi.cos()) + y * (sin * phi.sin()) + n * cos, from_size);
                sum += source[face][i];
            }
        }
        sum / (RINGS * SPOKES) as f32
    });
    (sky.map(|sky| cube(&[sky], wide)), cube(&[diffuse], 16), cube(&specular, sharp))
}

/// A cube texture from its mips' faces.
fn cube(mips: &[Faces], size: usize) -> Image {
    let mut data = Vec::new();
    for face in 0..6 {
        for mip in mips {
            data.extend(mip[face].iter().flat_map(|c| pack(*c).to_le_bytes()));
        }
    }
    let mut image = Image::new_uninit(
        Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 6 },
        TextureDimension::D2,
        TextureFormat::Rgb9e5Ufloat,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips.len() as u32;
    image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    image
}

/// Three floats in 32 bits: 9 bits each and a shared exponent.
fn pack(c: Vec3) -> u32 {
    let c = c.clamp(Vec3::ZERO, Vec3::splat(65_000.0));
    let max = c.max_element().max(1e-5);
    let mut exponent = (max.log2().floor() as i32).max(-16) + 16;
    let mut unit = 2f32.powi(exponent - 24);
    if (max / unit).round() >= 512.0 {
        exponent += 1;
        unit *= 2.0;
    }
    let part = |v: f32| (v / unit).round() as u32;
    part(c.x) | part(c.y) << 9 | part(c.z) << 18 | (exponent as u32) << 27
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_keeps_the_colour() {
        for c in [Vec3::new(0.1, 0.5, 0.9), Vec3::new(60.0, 1.0, 0.01), Vec3::splat(0.9999), Vec3::splat(1.0)] {
            let bits = pack(c);
            let unit = 2f32.powi((bits >> 27) as i32 - 24);
            let back = Vec3::new((bits & 511) as f32, (bits >> 9 & 511) as f32, (bits >> 18 & 511) as f32) * unit;
            assert!((back - c).abs().max_element() <= c.max_element() / 256.0, "{c} came back as {back}");
        }
    }

    /// The sun goes down and nothing jumps; the known moods are met on the way.
    #[test]
    fn the_hours_blend() {
        let at = |degrees: f32, cover: f32| {
            let mut weather = Weather::still(Mood::Afternoon);
            (weather.sun, weather.cover) = (Vec3::new(degrees.to_radians().cos(), degrees.to_radians().sin(), 0.0), cover);
            Air::of(&weather)
        };
        for cover in [0.0, 0.7, 1.0] {
            let mut before = at(-20.0, cover);
            for i in 1..1600 {
                let now = at(-20.0 + i as f32 * 0.05, cover);
                assert!((now.haze - before.haze).abs().max_element() < 0.02 && (now.lux - before.lux).abs() < 60.0, "a jump at {}", -20.0 + i as f32 * 0.05);
                before = now;
            }
        }
        assert!(at(-20.0, 0.0).bright() < 0.03 && at(-20.0, 0.0).lux == 0.0);
        assert!((at(8.9, 0.0).haze - Mood::Sunset.air().haze).length() < 0.01 && (at(31.3, 0.0).zenith - Mood::Afternoon.air().zenith).length() < 0.01);
        assert!((at(31.3, 1.0).middle - Mood::Rain.air().middle).length() < 0.05);
    }

    #[test]
    fn what_the_light_costs() {
        let from = std::time::Instant::now();
        std::hint::black_box(bake(&Mood::Afternoon.air(), 0, 128, false));
        println!("the light takes {:.0} ms to work out, every {EVERY} s, beside the game", from.elapsed().as_secs_f32() * 1000.0);
    }

    #[test]
    fn texels_and_directions_agree() {
        for face in 0..6 {
            for (i, u, v) in [(0, -0.75, -0.75), (6, 0.25, -0.25), (13, -0.25, 0.75)] {
                assert_eq!(texel(direction(face, u, v), 4), (face, i));
            }
        }
    }
}
