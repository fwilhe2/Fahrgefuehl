//! Trees and bushes. Up close a tree is built: a trunk, limbs, and cards of
//! leaves or needles laid out as they grow. Further off it is a picture: a
//! few of the same trees, drawn once at the start into one image, on
//! crossed planes.

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::{
    shapes::{Shape, srgb},
    textures::{self, hash},
};

/// An image being painted: brightness (tinted later by the mesh), and how
/// covered each pixel is.
pub struct Canvas {
    wide: usize,
    high: usize,
    pixels: Vec<[f32; 4]>,
}

/// The foliage's image: leaves on its left half, a fir's branch on its right.
const CELL: usize = 512;

impl Canvas {
    fn new(wide: usize, high: usize) -> Self {
        Self { wide, high, pixels: vec![[0.0; 4]; wide * high] }
    }

    /// Fills the pixels within `reach` of `at` where `color` gives one.
    fn blot(&mut self, at: Vec2, reach: f32, color: impl Fn(Vec2) -> Option<[f32; 3]>) {
        let (low, high) = ((at - reach).max(Vec2::ZERO), at + reach);
        for y in low.y as usize..(high.y.max(0.0) as usize + 1).min(self.high) {
            for x in low.x as usize..(high.x.max(0.0) as usize + 1).min(self.wide) {
                if let Some([r, g, b]) = color(Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - at) {
                    self.pixels[y * self.wide + x] = [r, g, b, 1.0];
                }
            }
        }
    }

    /// A pointed leaf of this length from `at` along `dir`.
    fn leaf(&mut self, at: Vec2, dir: Vec2, length: f32, light: f32, warm: f32) {
        let (middle, half) = (at + dir * length / 2.0, length / 2.0);
        self.blot(middle, half + 1.0, |p| {
            let (x, y) = (p.dot(dir) / half, p.perp_dot(dir) / half);
            let edge = 0.50 * (1.0 - x * x) * (1.0 - 0.25 * x);
            if x.abs() >= 1.0 || y.abs() >= edge {
                return None;
            }
            // A pale rib, one half in more light than the other.
            let light = light * if y.abs() < 0.05 { 1.12 } else if y > 0.0 { 1.0 } else { 0.86 };
            Some([light * (0.95 + 0.25 * warm), light, light * (0.85 - 0.25 * warm)])
        });
    }

    fn line(&mut self, a: Vec2, b: Vec2, thick: f32, color: [f32; 3]) {
        let along = b - a;
        let length = along.length().max(1e-3);
        let dir = along / length;
        self.blot((a + b) / 2.0, length / 2.0 + thick, |p| {
            let (x, y) = (p.dot(dir).abs() - length / 2.0, p.perp_dot(dir).abs());
            (x < 0.0 && y < thick / 2.0).then_some(color)
        });
    }

    fn at(&self, uv: Vec2) -> [f32; 4] {
        let x = ((uv.x * self.wide as f32) as usize).min(self.wide - 1);
        let y = ((uv.y * self.high as f32) as usize).min(self.high - 1);
        self.pixels[y * self.wide + x]
    }

    pub fn image(&self) -> Image {
        textures::cutout(self.wide, self.high, self.pixels.clone())
    }
}

/// Leaves on twigs, and a branch of a fir from its foot (left) to its tip.
pub fn foliage() -> Canvas {
    let mut canvas = Canvas::new(2 * CELL, CELL);
    let half = CELL as f32 / 2.0;
    let r = |k: i32, n: i32| hash(k, n, 401);
    // Twigs out of the middle, shoots off both their sides, leaves along
    // these: the ones behind first, in more shade.
    const TWIGS: i32 = 26;
    for t in 0..TWIGS {
        let front = t as f32 / (TWIGS - 1) as f32;
        let a = t as f32 * 2.399_96 + 0.6 * r(t, 0);
        let from = Vec2::splat(half) + Vec2::from_angle(a) * half * 0.05;
        let reach = half * (0.88 - 0.36 * front) * (0.78 + 0.22 * r(t, 1));
        let bend = (r(t, 2) - 0.5) * 1.0;
        let on = |s: f32| from + Vec2::from_angle(a + 0.5 * bend * s) * reach * s;
        canvas.line(from, on(0.9), 2.6, [0.40, 0.33, 0.25]);
        let shoots = (reach / 17.0) as i32;
        for k in 0..shoots {
            let q = |n: i32| hash(k + 40 * t, n, 405);
            let s = (k as f32 + 0.8) / shoots as f32;
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let away = a + bend * s + side * (1.05 - 0.75 * s) + (q(0) - 0.5) * 0.6;
            let length = half * (0.36 - 0.18 * s) * (0.7 + 0.5 * q(1));
            let (foot, dir) = (on(s), Vec2::from_angle(away));
            canvas.line(foot, foot + dir * length, 1.5, [0.38, 0.36, 0.24]);
            // Each shoot catches the light its own way.
            let light = (0.42 + 0.44 * front + 0.10 * s) * (0.80 + 0.36 * q(2));
            let warm = q(3);
            let leaves = (length / 7.0) as i32;
            for i in 0..=leaves {
                let f = i as f32 / leaves.max(1) as f32;
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let turn = side * (1.0 - 0.8 * f) + (hash(i, k + 40 * t, 406) - 0.5) * 0.9;
                let size = 19.0 * (0.75 + 0.5 * hash(i, k + 40 * t, 407));
                canvas.leaf(foot + dir * length * f, Vec2::from_angle(away + turn), size, light * (0.88 + 0.26 * hash(i, k + 40 * t, 408)), warm);
            }
        }
    }
    // The branch: a stem, twigs off both sides pointing forward, smaller ones
    // off these, needles all along them.
    let foot = Vec2::new(CELL as f32 + 12.0, half);
    let long = CELL as f32 - 32.0;
    let bark = [0.40, 0.33, 0.27];
    let needles = |canvas: &mut Canvas, a: Vec2, b: Vec2, light: f32, seed: i32| {
        let dir = (b - a).normalize_or(Vec2::X);
        let count = (a.distance(b) / 2.7) as i32;
        for k in 0..=count {
            let s = k as f32 / count.max(1) as f32;
            for side in [-1.0f32, 1.0] {
                let turn = side * (0.62 + 0.40 * hash(k, seed, 402));
                let length = 16.0 * (0.70 + 0.45 * hash(k, seed, 403)) * (1.0 - 0.35 * s);
                let light = light * (0.62 + 0.42 * hash(k, seed + side as i32, 404) + 0.16 * s);
                let from = a.lerp(b, s);
                canvas.line(from, from + Vec2::from_angle(turn).rotate(dir) * length, 2.0, [light * 0.95, light, light * 0.90]);
            }
        }
    };
    const PAIRS: i32 = 15;
    for k in 0..PAIRS {
        let s = (k as f32 + 0.3) / PAIRS as f32;
        for side in [-1.0f32, 1.0] {
            let n = 2 * k + (side > 0.0) as i32;
            let from = foot + Vec2::X * long * (s + 0.02 * side);
            // Longest a third of the way out.
            let length = half * 0.96 * (0.45 + 1.8 * s).min(1.18 - 1.05 * s).min(1.0) * (0.72 + 0.28 * r(n, 200));
            let dir = Vec2::from_angle(side * (1.0 - 0.30 * s + 0.16 * (r(n, 201) - 0.5)));
            let tip = from + dir * length;
            let light = 0.82 + 0.30 * r(n, 202);
            let small = (length / 26.0) as i32;
            for i in 1..small {
                let f = i as f32 / small as f32;
                let away = Vec2::from_angle(if i % 2 == 0 { 0.75 } else { -0.75 }).rotate(dir);
                let start = from + dir * length * f;
                needles(&mut canvas, start, start + away * (1.0 - 0.6 * f) * 40.0 * (0.7 + 0.5 * hash(i, n, 409)), light * 0.85, 1000 + 50 * n + i);
            }
            canvas.line(from, tip, 2.4, bark);
            needles(&mut canvas, from, tip, light, 300 + 4 * n);
        }
    }
    canvas.line(foot, foot + Vec2::X * long * 0.96, 4.0, bark);
    needles(&mut canvas, foot + Vec2::X * long * 0.1, foot + Vec2::X * long, 1.0, 900);
    canvas
}

/// Where a card's corners lie on the foliage's image.
const LEAVES: (Vec2, Vec2) = (Vec2::new(0.004, 0.008), Vec2::new(0.496, 0.992));
const BRANCH: (Vec2, Vec2) = (Vec2::new(0.504, 0.008), Vec2::new(0.996, 0.992));

/// What one plant adds to its wood's meshes.
#[derive(Default)]
pub struct Growth {
    /// Bark, and the dark inside the crowns.
    pub solid: Shape,
    /// Cards with leaves and needles.
    pub cards: Shape,
    /// Planes with whole trees on them.
    pub far: Shape,
}

/// A lump of darkness inside a crown, so nobody sees through it.
fn core(shape: &mut Shape, at: Vec3, size: Vec3, color: Vec3) {
    const SIDES: u32 = 6;
    let first = shape.positions.len() as u32;
    shape.vertex(at + Vec3::Y * size.y, Vec3::Y, color, Vec2::ZERO);
    shape.vertex(at - Vec3::Y * size.y, Vec3::NEG_Y, color * 0.6, Vec2::ZERO);
    for (ring, y) in [(0, 0.5f32), (1, -0.5)] {
        for k in 0..SIDES {
            let a = TAU * (k as f32 + 0.5 * ring as f32) / SIDES as f32;
            let out = Vec3::new(a.cos() * 0.866, y, a.sin() * 0.866);
            shape.vertex(at + out * size, out, color * (0.8 + 0.2 * y), Vec2::ZERO);
        }
    }
    for k in 0..SIDES {
        let next = (k + 1) % SIDES;
        let (a, b) = (first + 2 + k, first + 2 + next);
        let (c, d) = (a + SIDES, b + SIDES);
        shape.indices.extend([first, b, a, a, b, c, b, d, c, first + 1, c, d]);
    }
}

/// A lump of leaves: cards spread over it, facing mostly outward, lit as
/// if the whole crown round `heart` were one soft thing.
#[expect(clippy::too_many_arguments)]
fn clump(cards: &mut Shape, at: Vec3, size: Vec3, heart: Vec3, crown: Vec3, color: Vec3, count: i32, seed: u32) {
    for k in 0..count {
        let r = |n: i32| hash(k, n, seed + 77);
        // Evenly over the ball, but for its underside.
        let y = 1.0 - 1.65 * (k as f32 + 0.5) / count as f32;
        let a = k as f32 * 2.399_96 + r(0);
        let level = (1.0 - y * y).max(0.0).sqrt();
        let out = Vec3::new(level * a.cos(), y, level * a.sin());
        let p = at + out * size * (0.62 + 0.36 * r(1));
        let lean = Vec3::new(r(2) - 0.5, r(3) - 0.5, r(4) - 0.5) * 1.7;
        let turn = Quat::from_rotation_arc(Vec3::Z, (out + lean).normalize_or(Vec3::Z)) * Quat::from_rotation_z(r(5) * TAU);
        let half = size.x * (0.50 + 0.20 * r(6));
        let (x, up) = (turn * Vec3::X * half, turn * Vec3::Y * half);
        let tint = 0.88 + 0.24 * r(7);
        let first = cards.positions.len() as u32;
        for (c, u, v) in [(-x - up, 0.0, 1.0), (x - up, 1.0, 1.0), (x + up, 1.0, 0.0), (up - x, 0.0, 0.0)] {
            // In the crown: how far out and up, 0 deep inside to 1.
            let within = (p + c - heart) / crown;
            let open = (0.55 * within.length() + 0.38 * within.y + 0.10).clamp(0.0, 1.0);
            let normal = (within.normalize_or(Vec3::Y) + out * 0.5 + Vec3::Y * 0.3).normalize_or(Vec3::Y);
            cards.vertex(p + c, normal, color * tint * (0.30 + 0.78 * open), LEAVES.0 + (LEAVES.1 - LEAVES.0) * Vec2::new(u, v));
        }
        cards.indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

/// From one point to another, thinner toward the end.
fn limb(shape: &mut Shape, from: Vec3, to: Vec3, thick: (f32, f32), sides: u32, color: Vec3) {
    let along = to - from;
    let turn = Quat::from_rotation_arc(Vec3::Y, along.normalize_or(Vec3::Y));
    shape.round(Transform::from_translation(from).with_rotation(turn), thick.0, thick.1, along.length(), sides, color);
}

/// A broad-leaved tree: round and spreading, or slender with a pale trunk.
fn broadleaf(grown: &mut Growth, at: Vec3, height: f32, seed: u32) {
    let r = |k: i32| hash(k, 5, seed);
    let slender = r(8) > 0.72;
    let bark = if slender { srgb(0.62, 0.60, 0.55) } else { srgb(0.31, 0.25, 0.19) };
    let color = if slender {
        srgb(0.31, 0.42, 0.19).lerp(srgb(0.39, 0.46, 0.21), r(0))
    } else {
        srgb(0.27, 0.38, 0.17).lerp(srgb(0.20, 0.32, 0.15), r(0)).lerp(srgb(0.42, 0.43, 0.19), 0.35 * (r(1) - 0.75).max(0.0) * 4.0)
    };
    let (spread, tall, middle) = if slender { (0.19, 0.36, 0.62) } else { (0.32 + 0.05 * r(9), 0.35, 0.61) };
    let crown = Vec3::new(spread, tall, spread) * height;
    let heart = at + Vec3::Y * height * middle;
    let thick = height * if slender { 0.016 } else { 0.026 };
    let bend = Vec3::new(r(2) - 0.5, 0.0, r(3) - 0.5) * height * 0.07;
    let fork = at + bend + Vec3::Y * height * 0.36;
    limb(&mut grown.solid, at - Vec3::Y * 0.4, at + Vec3::Y * height * 0.05, (thick * 1.8, thick * 1.1), 7, bark);
    limb(&mut grown.solid, at + Vec3::Y * height * 0.045, fork, (thick * 1.1, thick * 0.8), 7, bark);
    limb(&mut grown.solid, fork, heart + Vec3::Y * height * 0.15, (thick * 0.8, thick * 0.25), 5, bark * 0.7);

    // The crown is lumps: one on top, the others round it, each on a limb.
    let lumps = if slender { 5 } else { 7 };
    let top = heart + Vec3::Y * crown.y * 0.48;
    let share = if slender { 0.74 } else { 0.54 };
    let lump = |grown: &mut Growth, p: Vec3, size: f32, tint: f32, k: i32| {
        let size = Vec3::new(size, size * if slender { 1.05 } else { 0.80 }, size);
        core(&mut grown.solid, p - Vec3::Y * size.y * 0.1, size * 0.60, color * 0.22);
        clump(&mut grown.cards, p, size, heart, crown, color * tint, 17, seed + 1 + k as u32);
    };
    lump(grown, top, crown.x * share * 1.1, 1.0, 0);
    for k in 0..lumps {
        let round = if slender { 0.42 * lumps as f32 } else { 1.0 };
        let a = TAU * (k as f32 * round + 0.7 * r(10 + k)) / lumps as f32;
        let up = if slender { (k as f32 / lumps as f32 - 0.55) * 1.3 } else { 0.30 * r(30 + k) - 0.30 + 0.35 * (k % 2) as f32 };
        let out = (if slender { 0.34 } else { 0.62 }) * (0.85 + 0.3 * r(20 + k));
        let p = heart + Vec3::new(a.cos() * out, up, a.sin() * out) * crown;
        if !slender {
            limb(&mut grown.solid, fork - Vec3::Y * height * 0.05 * r(40 + k), p, (thick * 0.5, thick * 0.15), 4, bark * 0.75);
        }
        lump(grown, p, crown.x * share * (0.82 + 0.3 * r(50 + k)), 0.90 + 0.2 * r(60 + k), 1 + k);
    }
}

/// A fir: whorls of branches, long and hanging below, short and rising
/// toward the top.
fn fir(grown: &mut Growth, at: Vec3, height: f32, seed: u32) {
    let r = |k: i32| hash(k, 6, seed);
    let color = srgb(0.17, 0.27, 0.18).lerp(srgb(0.23, 0.32, 0.18), r(0));
    let bark = srgb(0.29, 0.22, 0.17);
    let widest = height * (0.19 + 0.05 * r(1));
    let foot = 0.07 + 0.07 * r(2);
    limb(&mut grown.solid, at - Vec3::Y * 0.4, at + Vec3::Y * height * 0.96, (height * 0.019, height * 0.003), 6, bark);
    // The dark inside, following the outline.
    grown.solid.round(Transform::from_translation(at + Vec3::Y * height * (foot + 0.03)), widest * 0.50, 0.02, height * (0.86 - foot), 7, color * 0.16);
    const WHORLS: i32 = 12;
    let mut branch = |from: Vec3, out: Vec3, rise: f32, length: f32, wide: f32, fold: f32, tint: f32| {
        // Two halves folded along the stem like a roof.
        let along = (out + Vec3::Y * rise).normalize();
        let across = along.cross(Vec3::Y).normalize_or(Vec3::X);
        let over = across.cross(along);
        let half = length * wide;
        let mut corner = |u: f32, v: f32, side: f32| {
            // The tip hangs a little.
            let sag = Vec3::Y * length * 0.10 * u * u;
            let p = from + along * length * u + across * side * half * (1.0 - 0.35 * fold) - over * side.abs() * half * fold - sag;
            let normal = (out * 0.75 + Vec3::Y * 0.55 + across * side * 0.45).normalize();
            grown.cards.vertex(p, normal, color * tint * (0.34 + 0.80 * u) * (1.0 - 0.12 * side.abs()), BRANCH.0 + (BRANCH.1 - BRANCH.0) * Vec2::new(u, v))
        };
        let (a, b) = (corner(0.0, 0.5, 0.0), corner(1.0, 0.5, 0.0));
        let (c, d) = (corner(0.0, 0.0, -1.0), corner(1.0, 0.0, -1.0));
        let (e, f) = (corner(0.0, 1.0, 1.0), corner(1.0, 1.0, 1.0));
        grown.cards.indices.extend([c, a, d, d, a, b, a, e, b, b, e, f]);
    };
    for w in 0..WHORLS {
        let f = w as f32 / WHORLS as f32;
        let y = height * (foot + (0.94 - foot) * f);
        let length = (widest * (1.0 - f).powf(0.80) + height * 0.022) * (0.90 + 0.2 * r(20 + w));
        let count = if w < 9 { 5 } else { 4 };
        let turn = w as f32 * 1.1 + r(40 + w);
        for k in 0..count {
            let q = |n: i32| hash(k + 10 * w, n, seed + 5);
            let a = turn + TAU * (k as f32 + 0.35 * q(0)) / count as f32;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let from = at + Vec3::Y * (y + height * 0.03 * (q(1) - 0.5));
            // The branch, and what hangs from it and its neighbours.
            branch(from, out, -0.34 + 0.70 * f, length * (0.88 + 0.26 * q(2)), 0.44, 0.75, 0.90 + 0.26 * q(3));
            let b = a + TAU * (0.5 + 0.2 * (q(4) - 0.5)) / count as f32;
            let out = Vec3::new(b.cos(), 0.0, b.sin());
            branch(from + Vec3::Y * height * 0.022, out, -0.95 + 0.25 * f, length * (1.02 + 0.22 * q(5)), 0.62, 0.22, 0.72 + 0.26 * q(6));
        }
    }
    for k in 0..2 {
        let a = TAU * k as f32 / 4.0 + r(3);
        branch(at + Vec3::Y * height * 0.89, Vec3::new(a.cos(), 0.0, a.sin()) * 0.05, 1.0, height * 0.11, 0.22, 0.1, 1.05);
    }
}

/// A bush, `at` its middle.
pub fn bush(grown: &mut Growth, at: Vec3, size: f32, seed: u32) {
    let r = |k: i32| hash(k, 12, seed);
    let color = srgb(0.26, 0.37, 0.17).lerp(srgb(0.35, 0.41, 0.19), r(1));
    let half = Vec3::new(size * 1.1, size * 0.85, size * 1.1);
    core(&mut grown.solid, at - Vec3::Y * half.y * 0.35, half * 0.45, color * 0.16);
    // Three lumps grown together.
    for k in 0..3 {
        let a = TAU * (k as f32 + 0.5 * r(2)) / 3.0;
        let p = at + Vec3::new(a.cos(), 0.25 * (r(3 + k) - 0.5), a.sin()) * half * 0.40;
        clump(&mut grown.cards, p, half * 0.62, at - Vec3::Y * half.y * 0.4, half * 1.2, color, 11, seed + 1 + k as u32);
    }
}

/// The trees in the picture: broad ones, then firs.
const BROAD: i32 = 4;
const FIRS: i32 = 4;
const PICTURE: usize = 256;
/// Half as wide, and as high, as a picture shows of a tree one high.
const FRAME: (f32, f32) = (0.53, 1.08);
/// The height of the trees that were drawn, m.
const DRAWN: f32 = 11.0;

fn grow(grown: &mut Growth, at: Vec3, height: f32, is_fir: bool, seed: u32) {
    if is_fir {
        fir(grown, at, height, seed);
    } else {
        broadleaf(grown, at, height, seed);
    }
}

/// Every far tree's picture, side by side: the near ones, drawn from the
/// side without light but for the shade of their own crowns.
pub fn portraits(foliage: &Canvas) -> Image {
    const FINE: usize = 2;
    let side = PICTURE * FINE;
    let wide = BROAD.max(FIRS) as usize * PICTURE;
    let mut pixels = vec![[0.0f32; 4]; wide * 2 * PICTURE];
    for n in 0..BROAD + FIRS {
        let mut grown = Growth::default();
        grow(&mut grown, Vec3::ZERO, DRAWN, n >= BROAD, portrait_seed(n));
        let mut drawn = vec![([0.0f32; 4], f32::MIN); side * side];
        for (shape, image) in [(&grown.solid, None), (&grown.cards, Some(foliage))] {
            for corners in shape.indices.chunks_exact(3) {
                draw(&mut drawn, side, shape, [corners[0], corners[1], corners[2]].map(|i| i as usize), image);
            }
        }
        let (column, row) = ((n % BROAD) as usize, (n / BROAD) as usize);
        for y in 0..PICTURE {
            for x in 0..PICTURE {
                let mut sum = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = drawn[(y * FINE + dy) * side + x * FINE + dx].0;
                    for c in 0..3 {
                        sum[c] += p[c] * p[3];
                    }
                    sum[3] += p[3];
                }
                if sum[3] > 0.0 {
                    let color = [0, 1, 2].map(|c| {
                        let linear = sum[c] / sum[3];
                        Color::linear_rgb(linear, linear, linear).to_srgba().red
                    });
                    pixels[(row * PICTURE + y) * wide + column * PICTURE + x] = [color[0], color[1], color[2], sum[3] / 4.0];
                }
            }
        }
    }
    textures::cutout(wide, 2 * PICTURE, pixels)
}

/// Which tree picture `n` shows: broad ones first a slender one, then round.
fn portrait_seed(n: i32) -> u32 {
    let wanted = |seed: &u32| n >= BROAD || (hash(8, 5, *seed) > 0.72) == (n == 0);
    (5000 + 100 * n as u32..).find(wanted).unwrap()
}

/// One triangle into a tree's picture, seen along −z, nearest wins.
fn draw(drawn: &mut [([f32; 4], f32)], side: usize, shape: &Shape, corners: [usize; 3], image: Option<&Canvas>) {
    let p = corners.map(|i| Vec3::from_array(shape.positions[i]) / DRAWN);
    let on = p.map(|p| Vec2::new((p.x / FRAME.0 + 1.0) / 2.0, 1.0 - p.y / FRAME.1) * side as f32);
    let area = (on[1] - on[0]).perp_dot(on[2] - on[0]);
    if area.abs() < 1e-4 {
        return;
    }
    let low = on[0].min(on[1]).min(on[2]).max(Vec2::ZERO);
    let high = on[0].max(on[1]).max(on[2]).max(Vec2::ZERO);
    for y in low.y as usize..(high.y as usize + 1).min(side) {
        for x in low.x as usize..(high.x as usize + 1).min(side) {
            let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let a = (on[1] - q).perp_dot(on[2] - q) / area;
            let b = (on[2] - q).perp_dot(on[0] - q) / area;
            let w = [a, b, 1.0 - a - b];
            if w.iter().any(|w| *w < 0.0) {
                continue;
            }
            let mix = |of: &dyn Fn(usize) -> f32| (0..3).map(|k| w[k] * of(k)).sum::<f32>();
            let depth = mix(&|k| p[k].z);
            let pixel = &mut drawn[y * side + x];
            if depth <= pixel.1 {
                continue;
            }
            let mut color = [0, 1, 2].map(|c| mix(&|k| shape.colors[corners[k]][c]));
            if let Some(image) = image {
                let texel = image.at(Vec2::new(mix(&|k| shape.uvs[corners[k]][0]), mix(&|k| shape.uvs[corners[k]][1])));
                if texel[3] < 0.5 {
                    continue;
                }
                let light = Color::srgb(texel[0], texel[1], texel[2]).to_linear();
                color = [color[0] * light.red, color[1] * light.green, color[2] * light.blue];
            }
            *pixel = ([color[0], color[1], color[2], 1.0], depth);
        }
    }
}

/// A tree. `near` ones are built, the others are pictures on `planes`
/// crossed planes.
pub fn tree(grown: &mut Growth, at: Vec3, height: f32, is_fir: bool, seed: u32, near: bool, planes: i32) {
    if near {
        grow(grown, at, height, is_fir, seed);
        return;
    }
    let r = |k: i32| hash(k, 21, seed);
    let turn = r(0) * TAU;
    let tint = Vec3::new(0.90 + 0.22 * r(1), 0.90 + 0.18 * r(2), 0.92 + 0.12 * r(3));
    for k in 0..planes {
        let a = turn + std::f32::consts::PI * k as f32 / planes as f32;
        let across = Vec3::new(a.cos(), 0.0, a.sin());
        let n = if is_fir { BROAD + (4.0 * r(4)) as i32 % FIRS } else if r(5) > 0.72 { 0 } else { 1 + (3.0 * r(6)) as i32 % (BROAD - 1) };
        let cell = Vec2::new((n % BROAD) as f32, (n / BROAD) as f32);
        let grid = Vec2::new(BROAD.max(FIRS) as f32, 2.0);
        let mirrored = hash(k, 22, seed) > 0.5;
        let mut corner = |x: f32, y: f32| {
            let p = at + across * x * FRAME.0 * height + Vec3::Y * y * FRAME.1 * height;
            let normal = (across * x * 0.8 + Vec3::Y * (0.35 + 0.5 * y)).normalize();
            let u = (if mirrored { -x } else { x } * 0.992 + 1.0) / 2.0;
            grown.far.vertex(p, normal, tint, (cell + Vec2::new(u, 0.996 - 0.992 * y)) / grid)
        };
        let (a, b, c, d) = (corner(-1.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(-1.0, 1.0));
        grown.far.indices.extend([a, b, c, a, c, d]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_trees_have_a_picture_each() {
        let image = portraits(&foliage());
        let data = image.data.as_ref().unwrap();
        let wide = BROAD as usize * PICTURE;
        for n in 0..(BROAD + FIRS) as usize {
            let (x0, y0) = (n % 4 * PICTURE, n / 4 * PICTURE);
            let alpha = |x: usize, y: usize| data[4 * ((y0 + y) * wide + x0 + x) + 3];
            let covered = (0..PICTURE * PICTURE).filter(|i| alpha(i % PICTURE, i / PICTURE) > 127).count() as f32 / (PICTURE * PICTURE) as f32;
            assert!((0.10..0.65).contains(&covered), "tree {n} covers {covered}");
            // Nothing cut off at the sides or the top.
            assert!((0..PICTURE).all(|y| alpha(0, y) == 0 && alpha(PICTURE - 1, y) == 0 && alpha(y, 0) == 0), "tree {n} is cut off");
        }
        if let Ok(path) = std::env::var("RACING_SAVE_TREES") {
            std::fs::write(path, &data[..4 * wide * 2 * PICTURE]).unwrap();
        }
    }
}
