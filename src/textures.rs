//! Textures made in code: tiling noise, mip chains and normal maps. The
//! game ships no image files.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

/// A cheap repeatable hash of a lattice point, 0 to 1.
pub fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ seed.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFF_FFFF) as f32 / 16_777_215.0
}

/// Smooth noise, 0 to 1, repeating every `period` units (0: never).
pub fn noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let wrap = |v: i32| if period > 0 { v.rem_euclid(period) } else { v };
    let at = |dx: i32, dy: i32| hash(wrap(ix as i32 + dx), wrap(iy as i32 + dy), seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    top + (bottom - top) * sy
}

/// Octaves of [`noise`], 0 to 1.
pub fn fbm(x: f32, y: f32, period: i32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut weight, mut total, mut scale) = (0.0, 0.5, 0.0, 1);
    for k in 0..octaves {
        sum += weight * noise(x * scale as f32, y * scale as f32, period * scale, seed + k);
        total += weight;
        weight *= 0.5;
        scale *= 2;
    }
    sum / total
}

/// A square repeating texture from a colour (0 to 1 each) per pixel, with
/// its whole mip chain, so it doesn't shimmer in the distance.
pub fn tiling(size: usize, srgb: bool, mut pixel: impl FnMut(usize, usize) -> [f32; 4]) -> Image {
    let mut level: Vec<[f32; 4]> = (0..size * size).map(|i| pixel(i % size, i / size)).collect();
    let mut data = Vec::with_capacity(size * size * 6);
    let mut side = size;
    let mut levels = 0;
    loop {
        data.extend(level.iter().flatten().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
        levels += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|i| {
                let (x, y) = (2 * (i % half), 2 * (i / half));
                std::array::from_fn(|c| {
                    (level[y * side + x][c] + level[y * side + x + 1][c] + level[(y + 1) * side + x][c] + level[(y + 1) * side + x + 1][c]) / 4.0
                })
            })
            .collect();
        side = half;
    }
    let mut image = Image::new_uninit(
        Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm },
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

/// A repeating normal map from a height per pixel; `strength` is the
/// height of 1 in pixels.
pub fn normals(size: usize, strength: f32, height: impl Fn(usize, usize) -> f32) -> Image {
    let map: Vec<f32> = (0..size * size).map(|i| height(i % size, i / size)).collect();
    let at = |x: usize, y: usize| map[(y % size) * size + x % size];
    tiling(size, false, |x, y| {
        let dx = (at(x + size - 1, y) - at(x + 1, y)) * strength;
        let dy = (at(x, y + size - 1) - at(x, y + 1)) * strength;
        let n = Vec3::new(dx, dy, 1.0).normalize() * 0.5 + 0.5;
        [n.x, n.y, n.z, 1.0]
    })
}
