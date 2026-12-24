//! A 5×7 pixel alphabet, laid out as flat shapes: signs, boards and paint
//! on the road.

use bevy::prelude::*;

use crate::shapes::Shape;

/// Seven rows, five bits each, the left pixel highest.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'Ä' => [10, 0, 14, 17, 31, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 14],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'Ö' => [10, 0, 14, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'Ü' => [17, 0, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        '-' => [0, 0, 0, 14, 0, 0, 0],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        _ => [0; 7],
    }
}

/// Whether there is a letter for it.
#[cfg(test)]
pub fn known(c: char) -> bool {
    glyph(c) != [0; 7]
}

/// How wide `text` is when `height` tall.
pub fn width(text: &str, height: f32) -> f32 {
    (6 * text.chars().count()) as f32 * height / 7.0 - height / 7.0
}

impl Shape {
    /// `text` centred on `at`'s origin, in its x–y plane, facing its +z.
    pub fn text(&mut self, at: Transform, text: &str, height: f32, color: Vec3) {
        let pixel = height / 7.0;
        let left = -width(text, height) / 2.0;
        for (n, c) in text.chars().enumerate() {
            for (row, bits) in glyph(c).into_iter().enumerate() {
                let y = height / 2.0 - (row as f32 + 1.0) * pixel;
                let mut col = 0;
                while col < 5 {
                    let set = |k: u32| k < 5 && bits >> (4 - k) & 1 == 1;
                    let from = col;
                    while set(col) {
                        col += 1;
                    }
                    if col > from {
                        let x = |k: u32| left + (6 * n as u32 + k) as f32 * pixel;
                        let p = |x: f32, y: f32| at.transform_point(Vec3::new(x, y, 0.0));
                        self.quad([p(x(from), y), p(x(col), y), p(x(col), y + pixel), p(x(from), y + pixel)], color);
                    }
                    col += 1;
                }
            }
        }
    }
}

/// How much ink there is at `at` of `text` centred on nothing, `height`
/// metres tall, y up: 0 to 1, its corners rounded off.
pub fn ink(text: &str, at: Vec2, height: f32) -> f32 {
    let pixel = height / 7.0;
    let count = text.chars().count();
    let place = Vec2::new((at.x + width(text, height) / 2.0) / pixel, (height / 2.0 - at.y) / pixel) - 0.5;
    if place.x < -1.0 || place.y < -1.0 || place.y > 7.0 || place.x > (6 * count) as f32 {
        return 0.0;
    }
    let set = |x: i32, y: i32| {
        let inside = (0..7).contains(&y) && x >= 0 && x % 6 < 5;
        let bits = if inside { text.chars().nth((x / 6) as usize).map_or(0, |c| glyph(c)[y as usize]) } else { 0 };
        (bits >> (4 - (x % 6).clamp(0, 4)) & 1) as f32
    };
    let (x, y) = (place.x.floor(), place.y.floor());
    let f = place - Vec2::new(x, y);
    let (x, y) = (x as i32, y as i32);
    let row = |y: i32| set(x, y) + (set(x + 1, y) - set(x, y)) * f.x;
    let v = row(y) + (row(y + 1) - row(y)) * f.y;
    ((v - 0.42) * (pixel / 0.0030).max(1.0) + 0.5).clamp(0.0, 1.0)
}

/// `text` as white dots on nothing, like a scoreboard: for the HUD to tint
/// and scale.
pub fn image(text: &str) -> Image {
    const DOT: usize = 8;
    let count = text.chars().count().max(1);
    let (w, h) = ((6 * count - 1) * DOT, 7 * DOT);
    let glyphs: Vec<[u8; 7]> = text.chars().map(glyph).collect();
    let mut data = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (col, row) = (x / DOT, y / DOT);
            let lit = col % 6 < 5 && glyphs[col / 6][row] >> (4 - col % 6) & 1 == 1;
            let gap = x % DOT == DOT - 1 || y % DOT == DOT - 1;
            data[(y * w + x) * 4 + 3] = if !lit { 0 } else if gap { 110 } else { 255 };
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// A square picture for the HUD, its colour a function of the place in it,
/// 0 to 1 each way.
pub fn picture(size: u32, pixel: impl Fn(Vec2) -> [f32; 4]) -> Image {
    let data = (0..size * size)
        .flat_map(|i| pixel((Vec2::new((i % size) as f32, (i / size) as f32) + 0.5) / size as f32).map(|v| (v * 255.0) as u8))
        .collect();
    Image::new(
        bevy::render::render_resource::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}
