//! The sky and its light, in a few moods, worked out into a cube map at
//! startup and when the mood changes. The same sky lights the scene: blurred copies
//! of it are the ambient light and the reflections in paint and glass, and
//! its colour at the horizon is the haze things fade into.

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    camera::Hdr,
    core_pipeline::Skybox,
    light::{CascadeShadowConfigBuilder, EnvironmentMapLight},
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
        view::{ColorGrading, ColorGradingGlobal, ColorGradingSection},
    },
};
use serde::{Deserialize, Serialize};

use crate::{
    car::RoadGrip,
    textures::{fbm, noise},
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
}

impl Mood {
    pub const ALL: [Mood; 3] = [Mood::Afternoon, Mood::Sunset, Mood::Rain];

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
            },
        }
    }
}

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        // Everything ambient comes from the sky.
        app.insert_resource(GlobalAmbientLight { brightness: 0.0, ..default() }).init_resource::<Mood>().add_systems(Startup, light).add_systems(Update, hang);
    }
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
    mut suns: Query<(&mut DirectionalLight, &mut Transform)>,
    mut images: ResMut<Assets<Image>>,
    mut done: Local<Option<Mood>>,
) {
    if *done == Some(*mood) || cameras.is_empty() {
        return;
    }
    *done = Some(*mood);
    commands.insert_resource(RoadGrip(mood.grip()));
    let air = mood.air();
    let (sky, diffuse, specular) = bake(&air);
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
            DistanceFog {
                color: color(air.horizon(Vec3::NEG_Z.lerp(-air.sun, 0.7).with_y(0.0).normalize_or(Vec3::NEG_Z))),
                directional_light_color: color(air.haze_sun).with_alpha(0.035 * air.disc),
                directional_light_exponent: 10.0,
                falloff: FogFalloff::from_visibility_squared(air.visibility),
            },
            // The tonemapper pales and flattens; give some back.
            ColorGrading {
                global: ColorGradingGlobal { exposure: look("exposure", 0.3), post_saturation: look("saturation", 1.10), ..default() },
                shadows: ColorGradingSection { contrast: look("dark", 1.0), ..default() },
                midtones: ColorGradingSection { contrast: look("contrast", 1.0), ..default() },
                highlights: ColorGradingSection { contrast: look("bright", 1.0), ..default() },
            },
        ));
    }
}

impl Air {
/// The haze near the horizon, looking along `dir`.
fn horizon(&self, dir: Vec3) -> Vec3 {
    let toward = dir.dot(self.sun.with_y(0.0).normalize()) * 0.5 + 0.5;
    self.haze.lerp(self.haze_sun, toward.powi(3))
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
        let p = Vec2::new(dir.x, dir.z) / (up + 0.09) * 1.15 + Vec2::new(3.1, 8.4);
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

/// The sky for looking at, and blurred for diffuse and for ever rougher
/// specular reflections.
fn bake(air: &Air) -> (Image, Image, Image) {
    let sky = faces(SKY_SIZE, |d| {
        let disc = smoothstep(0.99990, 0.99996, d.dot(air.sun));
        radiance(air, d) + air.light * 60.0 * air.disc * disc
    });

    const SHARP: usize = 256;
    let mut pyramid = vec![faces(SHARP, |d| surroundings(air, d))];
    let mut size = SHARP;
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
            let (from, from_size) = (&pyramid[source], SHARP >> source);
            faces(SHARP >> m, |n| {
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
    let source = &pyramid[4];
    let from_size = SHARP >> 4;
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
    (cube(&[sky], SKY_SIZE), cube(&[diffuse], 16), cube(&specular, SHARP))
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

    #[test]
    fn texels_and_directions_agree() {
        for face in 0..6 {
            for (i, u, v) in [(0, -0.75, -0.75), (6, 0.25, -0.25), (13, -0.25, 0.75)] {
                assert_eq!(texel(direction(face, u, v), 4), (face, i));
            }
        }
    }
}
